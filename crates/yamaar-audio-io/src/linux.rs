//! The Linux back-end: one device list and one way to open a device over the sound services a computer can have.
//!
//! * A sound server (PulseAudio, or PipeWire through its PulseAudio side) is asked first. Its outputs and inputs are listed in
//!   its order under its descriptions ("Built-in Audio Analog Stereo").
//! * ALSA devices follow, except those on cards the server or JACK already uses: the same hardware is listed once.
//! * A running JACK server's devices come last, except when they are the server's under another name.
//!
//! With no server and no JACK this is the plain ALSA back-end. Services are loaded at run time and never started.
//! `Default Output` is the server's default, else JACK's first device, else ALSA's `default`.
//!
//! An id names the service and the service's own identity (`pulse:<sink name>`, `jack:<client>`, or an ALSA PCM name) and has
//! nothing to do with the shown name. No unsafe code here.

use crate::alsa::{self, AlsaBackend};
use crate::capture::CaptureStream;
use crate::device::*;
use crate::error::{AudioError, AudioResult};
use crate::pump::PumpStream;
use crate::{jack, pulse};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Rates a sound server is offered: it converts them itself.
const SERVER_RATES: [u32; 6] = [44100, 48000, 88200, 96000, 176400, 192000];
const SERVER_BUFFERS: [u32; 8] = [64, 128, 256, 512, 1024, 2048, 4096, 8192];
/// One refresh lists outputs, inputs and capabilities: the services are asked once for all of them.
const SAME_LOOK: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, Default)]
struct Services {
    pulse: Option<pulse::Snapshot>,
    jack: Option<jack::Snapshot>,
}

#[derive(Default)]
pub struct LinuxBackend {
    alsa: AlsaBackend,
    pulse: pulse::Client,
    jack: jack::Client,
    seen: Arc<Mutex<Option<(Instant, Services)>>>,
}

enum Target<'a> {
    Pulse(Option<&'a str>),
    Jack(jack::Node, u32, u32),
    Alsa(&'a str),
}

/// The device list of one direction (pure, so it is tested without any service).
fn compose(
    d: Direction,
    s: &Services,
    alsa: Vec<DeviceInfo>,
    cards: &[alsa::Card],
) -> Vec<DeviceInfo> {
    let mut out: Vec<DeviceInfo> = Vec::new();
    let mut used: Vec<u32> = Vec::new();
    if let Some(p) = &s.pulse {
        let (nodes, default) = match d {
            Direction::Output => (&p.sinks, &p.default_sink),
            Direction::Input => (&p.sources, &p.default_source),
        };
        used.extend(&p.cards);
        used.extend(nodes.iter().filter_map(|n| n.alsa.map(|a| a.0)));
        out.extend(nodes.iter().map(|n| DeviceInfo {
            id: format!("pulse:{}", n.name),
            name: n.description.clone(),
            backend: if p.pipewire { "pipewire" } else { "pulseaudio" },
            is_default: Some(&n.name) == default.as_ref(),
            // the server's stand-in for "no device at all"
            kind: if n.name == "auto_null" {
                DeviceKind::Pseudo
            } else {
                n.kind
            },
            ..Default::default()
        }));
    }
    let mut from_jack = Vec::new();
    if let Some(j) = &s.jack {
        let nodes = match d {
            Direction::Output => &j.outputs,
            Direction::Input => &j.inputs,
        };
        for n in nodes {
            let card = n
                .alsa
                .as_deref()
                .and_then(|c| alsa::find_card(cards, c).map(|c| c.number));
            used.extend(card);
            if out.iter().any(|o| o.name == n.client) {
                continue;
            }
            from_jack.push(DeviceInfo {
                id: format!("jack:{}", n.client),
                name: n.client.clone(),
                backend: "jack",
                is_default: s.pulse.is_none() && from_jack.is_empty(),
                ..Default::default()
            });
        }
    }
    let service_default = s.pulse.is_some() || !from_jack.is_empty();
    out.extend(alsa.into_iter().filter(|a| {
        let card = Some(&a.adapter)
            .filter(|c| !c.is_empty())
            .and_then(|c| alsa::find_card(cards, c).map(|c| c.number));
        !card.is_some_and(|c| used.contains(&c))
            && !(a.kind == DeviceKind::DefaultAlias && service_default)
    }));
    out.extend(from_jack);
    out
}

/// The listed id of the device an unlisted ALSA name means, when the services show which one that is.
fn trace(d: Direction, id: &str, s: &Services, cards: &[alsa::Card]) -> Option<String> {
    let (card, dev) = alsa::card_and_device(&alsa::pcm_name(cards, id)?)?;
    let number = alsa::find_card(cards, &card).map(|c| c.number);
    if let (Some(p), Some(n)) = (&s.pulse, number) {
        let nodes = match d {
            Direction::Output => &p.sinks,
            Direction::Input => &p.sources,
        };
        let same = |x: &&pulse::Node| match (x.alsa, dev) {
            (Some((c, Some(xd))), Some(d)) => c == n && xd == d,
            // one side does not say which device: only certain when the card has a single one here
            (Some((c, _)), _) => {
                c == n
                    && nodes
                        .iter()
                        .filter(|y| y.alsa.is_some_and(|a| a.0 == n))
                        .count()
                        == 1
            }
            (None, _) => false,
        };
        if let Some(x) = nodes.iter().find(same) {
            return Some(format!("pulse:{}", x.name));
        }
        if p.cards.contains(&n) {
            return None;
        }
    }
    Some(alsa::device_id(cards, &card, dev?))
}

impl LinuxBackend {
    pub fn new() -> LinuxBackend {
        LinuxBackend::default()
    }

    fn look(&self, fresh: bool) -> Services {
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, s)) = seen.as_ref() {
            if !fresh && at.elapsed() < SAME_LOOK {
                return s.clone();
            }
        }
        let s = Services {
            pulse: self.pulse.snapshot(),
            jack: self.jack.snapshot(),
        };
        *seen = Some((Instant::now(), s.clone()));
        s
    }

    fn list(&self, d: Direction, s: &Services) -> AudioResult<Vec<DeviceInfo>> {
        let alsa = match d {
            Direction::Output => self.alsa.list_devices(),
            Direction::Input => self.alsa.list_inputs(),
        };
        // a missing ALSA library matters only when nothing else is there
        let alsa = match alsa {
            Err(e) if s.pulse.is_none() && s.jack.is_none() => return Err(e),
            r => r.unwrap_or_default(),
        };
        Ok(compose(d, s, alsa, &alsa::cards()))
    }

    fn target<'a>(&self, d: Direction, id: Option<&'a str>) -> AudioResult<Target<'a>> {
        let s = self.look(false);
        if s.pulse.as_ref().is_some_and(|p| p.hangs) && !id.is_some_and(|i| i.starts_with("jack:"))
        {
            // opening would block this thread, also through ALSA's bridge to the server
            return Err(AudioError::BackendUnavailable(
                "the sound server does not answer".into(),
            ));
        }
        let jack = |name: Option<&str>| {
            let j = s.jack.as_ref()?;
            let nodes = match d {
                Direction::Output => &j.outputs,
                Direction::Input => &j.inputs,
            };
            let n = match name {
                Some(n) => nodes.iter().find(|x| x.client == n),
                None => nodes.first(),
            }?;
            Some(Target::Jack(n.clone(), j.rate, j.buffer))
        };
        match id {
            None if s.pulse.is_some() => Ok(Target::Pulse(None)),
            None => Ok(jack(None).unwrap_or(Target::Alsa("default"))),
            Some(i) => {
                if let Some(p) = i.strip_prefix("pulse:") {
                    Ok(Target::Pulse(Some(p)))
                } else if let Some(c) = i.strip_prefix("jack:") {
                    jack(Some(c)).ok_or_else(|| AudioError::DeviceNotFound(format!("JACK {c}")))
                } else {
                    Ok(Target::Alsa(i))
                }
            }
        }
    }

    /// A sound server's stream: which device it is on is read from the stream itself, since the server can move it.
    fn server_info(&self, d: Direction) -> (StreamInfo, Arc<AtomicU32>) {
        let on = Arc::new(AtomicU32::new(u32::MAX));
        let (seen, at) = (self.seen.clone(), on.clone());
        let info = StreamInfo {
            driver: self.name(),
            device: Some(Arc::new(move || {
                let seen = seen.lock().unwrap_or_else(|e| e.into_inner());
                let p = seen.as_ref()?.1.pulse.as_ref()?;
                let nodes = match d {
                    Direction::Output => &p.sinks,
                    Direction::Input => &p.sources,
                };
                let i = at.load(Relaxed);
                nodes
                    .iter()
                    .find(|n| n.index == i)
                    .map(|n| format!("pulse:{}", n.name))
            })),
            ..Default::default()
        };
        (info, on)
    }

    fn caps(&self, d: Direction, id: Option<&str>) -> AudioResult<Capabilities> {
        match self.target(d, id)? {
            Target::Pulse(_) => Ok(Capabilities {
                sample_rates: SERVER_RATES.to_vec(),
                buffer_sizes: SERVER_BUFFERS.to_vec(),
            }),
            Target::Jack(_, rate, buffer) => Ok(Capabilities {
                sample_rates: vec![rate],
                buffer_sizes: vec![buffer],
            }),
            Target::Alsa(name) => match d {
                Direction::Output => self.alsa.capabilities(Some(name)),
                Direction::Input => self.alsa.input_capabilities(name),
            },
        }
    }
}

impl AudioBackend for LinuxBackend {
    fn name(&self) -> &'static str {
        let seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        match seen.as_ref().map(|s| &s.1) {
            Some(Services { pulse: Some(p), .. }) if p.pipewire => "pipewire",
            Some(Services { pulse: Some(_), .. }) => "pulseaudio",
            Some(Services { jack: Some(_), .. }) => "jack",
            _ => "alsa",
        }
    }

    fn list_devices(&self) -> AudioResult<Vec<DeviceInfo>> {
        let s = self.look(true);
        self.list(Direction::Output, &s)
    }

    fn list_inputs(&self) -> AudioResult<Vec<DeviceInfo>> {
        let s = self.look(false);
        self.list(Direction::Input, &s)
    }

    fn capabilities(&self, id: Option<&str>) -> AudioResult<Capabilities> {
        self.caps(Direction::Output, id)
    }

    fn input_capabilities(&self, id: &str) -> AudioResult<Capabilities> {
        self.caps(Direction::Input, Some(id))
    }

    /// Ids saved before the sound server was used directly were ALSA names.
    fn canonical_id(&self, d: Direction, id: &str) -> Option<Canonical> {
        let s = self.look(false);
        if matches!(id, "default" | "pulse" | "pipewire") {
            return match d {
                Direction::Output => Some(Canonical::Default),
                Direction::Input => self
                    .list(d, &s)
                    .ok()?
                    .into_iter()
                    .find(|x| x.is_default && x.kind != DeviceKind::DefaultAlias)
                    .map(|x| Canonical::Device(x.id)),
            };
        }
        trace(d, id, &s, &alsa::cards()).map(Canonical::Device)
    }

    fn input_channel_names(&self, id: Option<&str>) -> AudioResult<Vec<String>> {
        let n = match self.target(Direction::Input, id)? {
            Target::Alsa(name) => return self.alsa.input_channel_names(Some(name)),
            Target::Jack(node, ..) => node.ports.len() as u16,
            Target::Pulse(name) => {
                let s = self.look(false);
                let p = s
                    .pulse
                    .ok_or_else(|| AudioError::BackendUnavailable("the sound server".into()))?;
                let name = name.map(str::to_string).or(p.default_source.clone());
                p.sources
                    .iter()
                    .find(|n| Some(&n.name) == name.as_ref())
                    .map(|n| n.channels)
                    .ok_or_else(|| AudioError::DeviceNotFound(name.unwrap_or_default()))?
            }
        };
        Ok((1..=n.clamp(1, MAX_CAPTURE_CHANNELS))
            .map(|k| format!("channel {k}"))
            .collect())
    }

    fn open_input(
        &self,
        id: Option<&str>,
        config: StreamConfig,
        callback: Box<dyn InputCallback>,
    ) -> AudioResult<Box<dyn InputStream>> {
        config.validate()?;
        match self.target(Direction::Input, id)? {
            Target::Pulse(name) => {
                let (info, on) = self.server_info(Direction::Input);
                let source = pulse::open_source(name, config, on, info.cancel.clone())?;
                Ok(Box::new(
                    CaptureStream::new(config, Box::new(source), callback).with_info(info),
                ))
            }
            Target::Jack(node, ..) => jack::open_input(&node, config, callback),
            Target::Alsa(name) => self.alsa.open_input(Some(name), config, callback),
        }
    }

    fn open_output(
        &self,
        id: Option<&str>,
        config: StreamConfig,
        callback: Box<dyn AudioCallback>,
    ) -> AudioResult<Box<dyn OutputStream>> {
        config.validate()?;
        match self.target(Direction::Output, id)? {
            Target::Pulse(name) => {
                let (info, on) = self.server_info(Direction::Output);
                let sink = pulse::open_sink(name, config, on, info.cancel.clone())?;
                Ok(Box::new(
                    PumpStream::new(config, Box::new(sink), callback, None).with_info(info),
                ))
            }
            Target::Jack(node, ..) => jack::open_output(&node, config, callback),
            Target::Alsa(name) => self.alsa.open_output(Some(name), config, callback),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(name: &str, desc: &str, alsa: Option<(u32, Option<u32>)>) -> pulse::Node {
        pulse::Node {
            index: 0,
            name: name.into(),
            description: desc.into(),
            channels: 2,
            kind: DeviceKind::Unknown,
            alsa,
        }
    }
    fn alsa(id: &str, name: &str, card: &str, kind: DeviceKind) -> DeviceInfo {
        DeviceInfo {
            id: id.into(),
            name: name.into(),
            backend: "alsa",
            kind,
            adapter: card.into(),
            is_default: kind == DeviceKind::DefaultAlias,
            ..Default::default()
        }
    }
    fn hardware() -> Vec<DeviceInfo> {
        use DeviceKind::*;
        vec![
            alsa("null", "Discard all samples", "", Pseudo),
            alsa("default", "Default ALSA Output", "", DefaultAlias),
            alsa(
                "plughw:CARD=PCH,DEV=0",
                "HDA Intel PCH, ALC257 Analog",
                "PCH",
                Unknown,
            ),
            alsa(
                "plughw:CARD=PCH,DEV=3",
                "HDA Intel PCH, HDMI 0",
                "PCH",
                Hdmi,
            ),
            alsa(
                "plughw:CARD=USB,DEV=0",
                "Scarlett 2i2 USB, USB Audio",
                "USB",
                Usb,
            ),
        ]
    }
    fn cards() -> Vec<alsa::Card> {
        let c = |number, id: &str| alsa::Card {
            number,
            id: id.into(),
            usb: None,
        };
        vec![c(0, "PCH"), c(1, "USB")]
    }
    fn server() -> pulse::Snapshot {
        pulse::Snapshot {
            pipewire: true,
            sinks: vec![
                node("alsa_output.usb", "Scarlett 2i2 USB", Some((1, Some(0)))),
                node(
                    "alsa_output.pci",
                    "Built-in Audio Analog Stereo",
                    Some((0, Some(0))),
                ),
            ],
            sources: vec![node(
                "alsa_input.pci",
                "Built-in Audio Analog Stereo",
                Some((0, Some(0))),
            )],
            default_sink: Some("alsa_output.pci".into()),
            default_source: Some("alsa_input.pci".into()),
            cards: vec![0, 1],
            hangs: false,
        }
    }
    fn names(v: &[DeviceInfo]) -> Vec<(&str, &str, bool)> {
        v.iter()
            .filter(|d| d.kind != DeviceKind::Pseudo)
            .map(|d| (d.id.as_str(), d.name.as_str(), d.is_default))
            .collect()
    }

    #[test]
    fn a_servers_devices_are_listed_once_in_its_order() {
        let s = Services {
            pulse: Some(server()),
            jack: None,
        };
        let v = compose(Direction::Output, &s, hardware(), &cards());
        assert_eq!(
            names(&v),
            [
                ("pulse:alsa_output.usb", "Scarlett 2i2 USB", false),
                (
                    "pulse:alsa_output.pci",
                    "Built-in Audio Analog Stereo",
                    true
                ),
            ]
        );
        assert!(v.iter().any(|d| d.id == "null"), "still usable by its id");
        assert_eq!(v[0].backend, "pipewire");
    }

    #[test]
    fn a_card_the_server_does_not_manage_is_listed_from_alsa() {
        let mut p = server();
        p.cards = vec![0];
        p.sinks.remove(0);
        let s = Services {
            pulse: Some(p),
            jack: None,
        };
        let v = compose(Direction::Output, &s, hardware(), &cards());
        assert_eq!(
            names(&v),
            [
                (
                    "pulse:alsa_output.pci",
                    "Built-in Audio Analog Stereo",
                    true
                ),
                (
                    "plughw:CARD=USB,DEV=0",
                    "Scarlett 2i2 USB, USB Audio",
                    false
                ),
            ]
        );
    }

    #[test]
    fn without_services_it_is_alsa_alone() {
        let v = compose(
            Direction::Output,
            &Services::default(),
            hardware(),
            &cards(),
        );
        assert_eq!(v, hardware());
    }

    #[test]
    fn jacks_device_replaces_the_alsa_name_of_its_card_and_a_servers_twin_is_dropped() {
        let j = |client: &str, alsa: Option<&str>| jack::Node {
            client: client.into(),
            ports: vec![format!("{client}:playback_1")],
            alsa: alsa.map(str::to_string),
        };
        let mut s = Services {
            pulse: None,
            jack: Some(jack::Snapshot {
                outputs: vec![j("system", Some("USB"))],
                inputs: vec![],
                rate: 48000,
                buffer: 256,
            }),
        };
        let v = compose(Direction::Output, &s, hardware(), &cards());
        assert_eq!(
            names(&v),
            [
                (
                    "plughw:CARD=PCH,DEV=0",
                    "HDA Intel PCH, ALC257 Analog",
                    false
                ),
                ("plughw:CARD=PCH,DEV=3", "HDA Intel PCH, HDMI 0", false),
                ("jack:system", "system", true),
            ]
        );
        s.pulse = Some(server());
        s.jack.as_mut().unwrap().outputs = vec![j("Built-in Audio Analog Stereo", None)];
        let v = compose(Direction::Output, &s, hardware(), &cards());
        assert_eq!(names(&v).len(), 2, "{v:?}");
    }

    #[test]
    fn a_servers_stand_in_for_no_device_is_not_offered() {
        let mut p = server();
        p.sinks = vec![node("auto_null", "Dummy Output", None)];
        p.cards.clear();
        let s = Services {
            pulse: Some(p),
            jack: None,
        };
        let v = compose(Direction::Output, &s, vec![], &[]);
        assert_eq!(v[0].kind, DeviceKind::Pseudo);
    }

    #[test]
    fn an_old_alsa_id_finds_the_same_hardware_and_never_another() {
        let s = Services {
            pulse: Some(server()),
            jack: None,
        };
        let t = |id: &str, s: &Services| trace(Direction::Output, id, s, &cards());
        assert_eq!(
            t("front:CARD=PCH,DEV=0", &s).as_deref(),
            Some("pulse:alsa_output.pci")
        );
        assert_eq!(t("hw:1,0", &s).as_deref(), Some("pulse:alsa_output.usb"));
        assert_eq!(
            t("hw:CARD=PCH,DEV=3", &s),
            None,
            "the HDMI socket is not the analog output"
        );
        assert_eq!(t("something", &s), None);
        let none = Services::default();
        assert_eq!(
            t("sysdefault:CARD=USB", &none).as_deref(),
            Some("plughw:CARD=USB,DEV=0")
        );
        assert_eq!(t("hw:1,0", &none).as_deref(), Some("plughw:CARD=USB,DEV=0"));
    }

    /// The same USB interface under ALSA's old name, its lasting id and the server's name.
    #[test]
    fn a_usb_interface_is_followed_between_alsa_and_a_server() {
        let mut c = cards();
        c[1].usb = Some("1235:8210:AAA".into());
        let alone = Services::default();
        let with = Services {
            pulse: Some(server()),
            jack: None,
        };
        let t = |id: &str, s: &Services| trace(Direction::Output, id, s, &c);
        let id = "alsa-usb:1235:8210:AAA,DEV=0";
        assert_eq!(t("hw:CARD=USB,DEV=0", &alone).as_deref(), Some(id));
        assert_eq!(t(id, &with).as_deref(), Some("pulse:alsa_output.usb"));
        assert_eq!(
            t("alsa-usb:1235:8210:BBB,DEV=0", &with),
            None,
            "another unit"
        );
    }
}
