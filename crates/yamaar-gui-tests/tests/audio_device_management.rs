//! Audio device management through the real shell, with a back-end that plays the part of each operating system (TEST DOUBLES:
//! they prove naming, order, identity, saving and recovery; they say nothing about real CoreAudio, Windows or sound cards).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use yamaar_app::device_host::DeviceHost;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::labels::Naming;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_audio_io::*;
use yamaar_midi_io::scripted::Scripted;
use yamaar_ui::settings::SettingsRequest as R;

struct World {
    naming: Naming,
    outputs: Vec<DeviceInfo>,
    inputs: Vec<DeviceInfo>,
    manual: ManualBackend,
    /// rates the inputs accept
    input_rates: Vec<u32>,
    capability_questions: usize,
}

#[derive(Clone)]
struct Os(Arc<Mutex<World>>);

impl AudioBackend for Os {
    fn name(&self) -> &'static str {
        "double"
    }
    fn naming(&self) -> Naming {
        self.0.lock().unwrap().naming
    }
    fn list_devices(&self) -> AudioResult<Vec<DeviceInfo>> {
        Ok(self.0.lock().unwrap().outputs.clone())
    }
    fn list_inputs(&self) -> AudioResult<Vec<DeviceInfo>> {
        Ok(self.0.lock().unwrap().inputs.clone())
    }
    fn capabilities(&self, _: Option<&str>) -> AudioResult<Capabilities> {
        let mut w = self.0.lock().unwrap();
        w.capability_questions += 1;
        w.manual.capabilities(None)
    }
    fn input_capabilities(&self, _: &str) -> AudioResult<Capabilities> {
        Ok(Capabilities {
            sample_rates: self.0.lock().unwrap().input_rates.clone(),
            buffer_sizes: vec![],
        })
    }
    fn canonical_id(&self, d: Direction, id: &str) -> Option<Canonical> {
        match (d, id) {
            (Direction::Output, "default") => Some(Canonical::Default),
            (Direction::Output, "old-spk") => Some(Canonical::Device("spk".into())),
            _ => None,
        }
    }
    fn open_output(
        &self,
        _: Option<&str>,
        c: StreamConfig,
        cb: Box<dyn AudioCallback>,
    ) -> AudioResult<Box<dyn OutputStream>> {
        self.0.lock().unwrap().manual.open_output(None, c, cb)
    }
}

fn dev(id: &str, name: &str, kind: DeviceKind, role: DeviceRole, adapter: &str) -> DeviceInfo {
    DeviceInfo {
        id: id.into(),
        name: name.into(),
        backend: "double",
        kind,
        role,
        adapter: adapter.into(),
        ..Default::default()
    }
}

fn os(naming: Naming, outputs: Vec<DeviceInfo>, inputs: Vec<DeviceInfo>) -> Os {
    Os(Arc::new(Mutex::new(World {
        naming,
        outputs,
        inputs,
        manual: ManualBackend::default(),
        input_rates: vec![44100, 48000],
        capability_questions: 0,
    })))
}

use DeviceKind as K;
use DeviceRole as Ro;

fn mac() -> Os {
    let mut usb = dev("usb", "Scarlett 2i2 USB", K::Usb, Ro::Other, "");
    usb.is_default = true;
    os(
        Naming::Mac,
        vec![
            dev("spk", "MacBook Pro Speakers", K::BuiltIn, Ro::Speaker, ""),
            usb,
        ],
        vec![
            dev(
                "mic",
                "MacBook Pro Microphone",
                K::BuiltIn,
                Ro::Microphone,
                "",
            ),
            dev("usb-in", "Scarlett 2i2 USB", K::Usb, Ro::Other, ""),
        ],
    )
}

fn windows() -> Os {
    let rt = "Realtek(R) Audio|VEN_10EC";
    os(
        Naming::Windows,
        vec![
            dev(
                "hdmi",
                "LG (NVIDIA High Definition Audio)",
                K::Hdmi,
                Ro::Other,
                "NVIDIA",
            ),
            dev(
                "rt",
                "Speakers (Realtek(R) Audio)",
                K::Unknown,
                Ro::Speaker,
                rt,
            ),
        ],
        vec![dev(
            "rtm",
            "Microphone (Realtek(R) Audio)",
            K::Unknown,
            Ro::Microphone,
            rt,
        )],
    )
}

fn linux() -> Os {
    os(
        Naming::Native,
        vec![
            dev("n", "Discard all samples", K::Pseudo, Ro::Other, ""),
            dev("h", "HDMI / DisplayPort", K::Hdmi, Ro::Other, ""),
            dev(
                "a",
                "Built-in Audio Analog Stereo",
                K::BuiltIn,
                Ro::Other,
                "",
            ),
            dev("u", "USB Audio", K::Usb, Ro::Other, ""),
        ],
        vec![
            dev("ui", "USB Audio", K::Usb, Ro::Other, ""),
            dev(
                "ai",
                "Built-in Audio Analog Stereo",
                K::BuiltIn,
                Ro::Other,
                "",
            ),
        ],
    )
}

/// A settings folder of one test, removed at its end.
struct Tmp(PathBuf);
impl std::ops::Deref for Tmp {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn tmp(name: &str) -> Tmp {
    let d = std::env::temp_dir().join(format!("yamaar-adm-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    Tmp(d)
}

fn shell(b: &Os, dir: &Path) -> StudioShell {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.install_devices(DeviceHost::with_backends(
        Box::new(b.clone()),
        Box::new(Scripted::new()),
        Some(dir.to_path_buf()),
    ));
    sh
}

fn request(sh: &mut StudioShell, r: R) {
    sh.app.studio.settings.requests.push(r);
    sh.pump_settings();
}

fn boxes(sh: &StudioShell) -> (Vec<String>, Vec<String>) {
    let a = &sh.app.studio.settings.audio;
    let t = |v: Vec<(String, bool)>| v.into_iter().map(|l| l.0).collect();
    (t(a.output_lines()), t(a.input_lines()))
}

#[test]
fn every_system_shows_exactly_the_requested_names_in_the_requested_order() {
    let d = tmp("names");
    let (o, i) = boxes(&shell(&mac(), &d));
    assert_eq!(o, ["Default Output", "Built-in Output", "Scarlett 2i2 USB"]);
    assert_eq!(i, ["No Input", "Built-in Microphone", "Scarlett 2i2 USB"]);
    let (o, i) = boxes(&shell(&windows(), &d));
    assert_eq!(
        o,
        [
            "Default Output",
            "Speakers (Realtek (R) Audio)",
            "LG (NVIDIA High Definition Audio)"
        ]
    );
    assert_eq!(i, ["No Input", "Microphone (Realtek (R) Audio)"]);
    let (o, i) = boxes(&shell(&linux(), &d));
    assert_eq!(
        o,
        [
            "Default Output",
            "HDMI / DisplayPort",
            "Built-in Audio Analog Stereo",
            "USB Audio"
        ]
    );
    assert_eq!(i, ["No Input", "USB Audio", "Built-in Audio Analog Stereo"]);
}

#[test]
fn a_mac_without_built_in_devices_says_so_and_still_plays() {
    let b = mac();
    {
        let mut w = b.0.lock().unwrap();
        w.outputs.remove(0);
        w.inputs.clear();
    }
    let d = tmp("mac-none");
    let mut sh = shell(&b, &d);
    let (o, i) = boxes(&sh);
    assert_eq!(
        o,
        [
            "Default Output",
            "Built-in Output  (not available)",
            "Scarlett 2i2 USB"
        ]
    );
    assert_eq!(i, ["No Input", "Built-in Microphone  (not available)"]);
    assert_eq!(sh.app.studio.settings.audio.outputs_ok, [false, true]);
    request(&mut sh, R::SetOutput(Some(0)));
    request(&mut sh, R::SetInput(Some(0)));
    let h = sh.devices().unwrap();
    assert!(
        h.status
            .contains("\"Built-in Microphone\" is not available"),
        "{}",
        h.status
    );
    assert_eq!(
        (&h.audio.wanted.device, &h.audio.wanted.input),
        (&None, &None)
    );
    assert!(h.running().is_some());
}

/// An external interface on a Mac: both directions chosen, saved, unplugged and back.
#[test]
fn external_devices_on_a_mac_are_chosen_and_recovered_like_any_other() {
    let b = mac();
    let d = tmp("mac-ext");
    let mut sh = shell(&b, &d);
    request(&mut sh, R::SetOutput(Some(1)));
    request(&mut sh, R::SetInput(Some(1)));
    let used = |sh: &StudioShell| {
        let r = sh.devices().unwrap().running().unwrap().setup.clone();
        (r.device, r.input)
    };
    let ext = (Some("usb".to_string()), Some("usb-in".to_string()));
    assert_eq!(
        used(&sh),
        (ext.0.clone(), None),
        "the input opens when it is needed"
    );
    drop(sh);
    let mut sh = shell(&b, &d);
    assert_eq!(used(&sh), ext, "after a restart");
    let (o, i) = {
        let mut w = b.0.lock().unwrap();
        (w.outputs.pop().unwrap(), w.inputs.pop().unwrap())
    };
    sh.pump_devices();
    assert_eq!(used(&sh), (None, None));
    assert_eq!(boxes(&sh).0[2], "Scarlett 2i2 USB  (not connected)");
    assert_eq!(boxes(&sh).1[2], "Scarlett 2i2 USB  (not connected)");
    {
        let mut w = b.0.lock().unwrap();
        w.outputs.push(o);
        w.inputs.push(i);
    }
    sh.pump_devices();
    assert_eq!(used(&sh), ext, "plugged in again");
}

/// The label is not the identity: what is chosen, saved and opened is the id.
#[test]
fn the_choice_is_saved_by_identity_and_found_after_a_restart_under_another_name() {
    let b = mac();
    let d = tmp("identity");
    let mut sh = shell(&b, &d);
    request(&mut sh, R::SetOutput(Some(0)));
    request(&mut sh, R::SetInput(Some(0)));
    request(&mut sh, R::SetRate(44100));
    request(&mut sh, R::SetBuffer(256));
    let text = std::fs::read_to_string(d.join("audio-device.json")).unwrap();
    for part in ["\"spk\"", "\"mic\"", "\"Built-in Output\"", "44100", "256"] {
        assert!(text.contains(part), "{part} in {text}");
    }
    b.0.lock().unwrap().outputs[0].name = "Renamed Speakers".into();
    let sh = shell(&b, &d);
    let run = sh.devices().unwrap().running().unwrap().setup.clone();
    assert_eq!(run.device.as_deref(), Some("spk"));
    assert_eq!(run.input.as_deref(), Some("mic"));
    assert_eq!((run.sample_rate, run.buffer, run.note), (44100, 256, None));
}

#[test]
fn input_and_output_do_not_depend_on_each_other() {
    let b = linux();
    let d = tmp("independent");
    let mut sh = shell(&b, &d);
    let opened = |b: &Os| {
        let w = b.0.lock().unwrap();
        let l = w.manual.last.lock().unwrap();
        l.as_ref().map(|a| Arc::as_ptr(a) as usize)
    };
    let first = opened(&b);
    request(&mut sh, R::SetInput(Some(1)));
    assert_eq!(
        opened(&b),
        first,
        "choosing an input leaves the playing stream alone"
    );
    request(&mut sh, R::SetOutput(Some(2)));
    let w = sh.devices().unwrap().audio.wanted.clone();
    assert_eq!(
        (w.device.as_deref(), w.input.as_deref()),
        (Some("u"), Some("ai"))
    );
    assert_ne!(opened(&b), first);
    request(&mut sh, R::SetInput(None));
    let w = sh.devices().unwrap().audio.wanted.clone();
    assert_eq!((w.device.as_deref(), w.input), (Some("u"), None));
    assert!(
        sh.devices().unwrap().running().is_some(),
        "No Input keeps playback"
    );
}

#[test]
fn an_input_that_cannot_run_at_the_rate_is_refused_before_it_is_opened() {
    let b = linux();
    b.0.lock().unwrap().input_rates = vec![16000];
    let d = tmp("inrate");
    let mut sh = shell(&b, &d);
    request(&mut sh, R::SetInput(Some(0)));
    let h = sh.devices().unwrap();
    assert!(
        h.status.contains("does not accept 48000 Hz"),
        "{}",
        h.status
    );
    assert_eq!(h.audio.wanted.input, None);
}

#[test]
fn a_missing_device_is_named_and_never_replaced_silently() {
    let b = linux();
    let d = tmp("missing");
    let mut sh = shell(&b, &d);
    request(&mut sh, R::SetOutput(Some(2)));
    request(&mut sh, R::SetInput(Some(0)));
    drop(sh);
    // both are unplugged before the next start; another device happens to have the same name
    {
        let mut w = b.0.lock().unwrap();
        w.outputs.pop();
        w.outputs
            .push(dev("other", "USB Audio", K::Usb, Ro::Other, ""));
        w.inputs.remove(0);
    }
    let mut sh = shell(&b, &d);
    let r = sh.devices().unwrap().running().unwrap().setup.clone();
    assert_eq!(
        (r.device, r.input),
        (None, None),
        "the same name is not the same device"
    );
    let note = r.note.unwrap();
    assert!(
        note.contains("\"USB Audio\" is not available; using the default device."),
        "{note}"
    );
    assert!(
        note.contains("the input \"USB Audio\" is not connected"),
        "{note}"
    );
    assert!(sh.app.studio.status_message.contains("is not available"));
    let a = &sh.app.studio.settings.audio;
    assert_eq!(a.output_name(), "USB Audio  (not connected)");
    assert_eq!(a.input_name(), "USB Audio  (not connected)");
    // plugged in again: both come back by themselves
    {
        let mut w = b.0.lock().unwrap();
        w.outputs.push(dev("u", "USB Audio", K::Usb, Ro::Other, ""));
        w.inputs.push(dev("ui", "USB Audio", K::Usb, Ro::Other, ""));
    }
    sh.pump_devices();
    let r = sh.devices().unwrap().running().unwrap().setup.clone();
    assert_eq!(
        (r.device.as_deref(), r.input.as_deref()),
        (Some("u"), Some("ui"))
    );
}

#[test]
fn losing_the_input_is_said_and_playback_goes_on() {
    let b = linux();
    let d = tmp("inputloss");
    let mut sh = shell(&b, &d);
    request(&mut sh, R::SetInput(Some(0)));
    let before = sh
        .devices()
        .unwrap()
        .running()
        .unwrap()
        .setup
        .device
        .clone();
    b.0.lock().unwrap().inputs.remove(0);
    sh.pump_devices();
    assert!(sh
        .app
        .studio
        .status_message
        .contains("the input \"USB Audio\" is not connected"));
    assert_eq!(
        sh.devices().unwrap().running().unwrap().setup.device,
        before
    );
    assert!(sh
        .app
        .studio
        .settings
        .audio
        .inputs_text()
        .starts_with("The chosen input cannot be used now"));
}

#[test]
fn default_output_follows_the_system_and_shows_which_device_that_is() {
    let b = mac();
    let d = tmp("follow");
    let mut sh = shell(&b, &d);
    let info = |sh: &StudioShell| sh.app.studio.settings.audio.info.clone();
    assert!(
        info(&sh).starts_with("Running on \"Scarlett 2i2 USB\""),
        "{}",
        info(&sh)
    );
    {
        let mut w = b.0.lock().unwrap();
        w.outputs[0].is_default = true;
        w.outputs[1].is_default = false;
    }
    sh.pump_devices();
    assert!(
        info(&sh).starts_with("Running on \"Built-in Output\""),
        "{}",
        info(&sh)
    );
    assert_eq!(sh.app.studio.settings.audio.output_name(), "Default Output");
}

#[test]
fn ids_of_earlier_versions_are_understood_by_the_back_end_only() {
    let d = tmp("migrate");
    std::fs::create_dir_all(&*d).unwrap();
    let write = |id: &str| {
        std::fs::write(
            d.join("audio-device.json"),
            format!(r#"{{"version":1,"output":"{id}","sampleRate":0,"bufferSize":0}}"#),
        )
        .unwrap()
    };
    let used = |d: &Path| {
        let sh = shell(&mac(), d);
        let h = sh.devices().unwrap();
        (
            h.audio.wanted.device.clone(),
            h.running().unwrap().setup.note.is_some(),
        )
    };
    write("old-spk");
    assert_eq!(used(&d), (Some("spk".into()), false));
    write("default");
    assert_eq!(used(&d), (None, false));
    write("somebody else's");
    assert_eq!(used(&d), (Some("somebody else's".into()), true));
}

/// A service that was started again with another rate (JACK): the stream comes back at that rate, and the change is said.
#[test]
fn a_lost_stream_comes_back_with_what_the_device_accepts_now() {
    let b = linux();
    let d = tmp("newrate");
    let mut sh = shell(&b, &d);
    sh.set_stream_retry(std::time::Duration::ZERO);
    {
        let mut w = b.0.lock().unwrap();
        w.manual.supported_rates = vec![44100];
        *w.manual.stream_error.lock().unwrap() =
            Some(AudioError::StreamFailed("the server stopped".into()));
    }
    sh.pump_devices();
    let r = sh
        .devices()
        .unwrap()
        .running()
        .expect("running")
        .setup
        .clone();
    assert_eq!(r.sample_rate, 44100);
    assert!(r.note.unwrap().contains("does not accept 48000 Hz"));
}

/// The periodic look does not ask (and so does not open) the device again while nothing changed.
#[test]
fn looking_for_devices_leaves_the_playing_device_alone() {
    let b = linux();
    let d = tmp("quiet");
    let mut sh = shell(&b, &d);
    let asked = |b: &Os| b.0.lock().unwrap().capability_questions;
    let before = asked(&b);
    for _ in 0..5 {
        sh.pump_devices();
    }
    assert_eq!(asked(&b), before);
    request(&mut sh, R::RefreshAudio);
    assert!(asked(&b) > before, "the button asks everything again");
}
