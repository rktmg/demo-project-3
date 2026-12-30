//! macOS device discovery: what CoreAudio's property lists mean. Pure over [`Hal`], so it is tested on every system with a
//! stand-in; the calls themselves are in `coreaudio.rs`.
//!
//! Identity is the device UID (`kAudioDevicePropertyDeviceUID`), which CoreAudio keeps across restarts and reconnections; the
//! numeric AudioObjectID changes and is never saved.

use crate::device::{Capabilities, DeviceInfo, DeviceKind, DeviceRole, Direction};

pub const SYSTEM: u32 = 1;
pub const fn code(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}
pub const GLOBAL: u32 = code(b"glob");
const DEVICES: u32 = code(b"dev#");
const DEFAULT_OUT: u32 = code(b"dOut");
const DEFAULT_IN: u32 = code(b"dIn ");
const UID: u32 = code(b"uid ");
const NAME: u32 = code(b"lnam");
const TRANSPORT: u32 = code(b"tran");
const ALIVE: u32 = code(b"livn");
const HIDDEN: u32 = code(b"hidn");
const STREAM_CONFIG: u32 = code(b"slay");
const SOURCE: u32 = code(b"ssrc");
const RATES: u32 = code(b"nsr#");
const BUFFER_RANGE: u32 = code(b"fsz#");

pub const PREFIX: &str = "coreaudio:";
pub const BACKEND: &str = "coreaudio-audioqueue";

const USUAL_RATES: [u32; 6] = [44100, 48000, 88200, 96000, 176400, 192000];
const USUAL_BUFFERS: [u32; 7] = [64, 128, 256, 512, 1024, 2048, 4096];

/// CoreAudio's property calls.
pub trait Hal {
    /// The property's bytes, `None` when the object does not have it.
    fn data(&self, object: u32, selector: u32, scope: u32) -> Option<Vec<u8>>;
    /// A CFString property.
    fn text(&self, object: u32, selector: u32) -> Option<String>;
}

fn scope(d: Direction) -> u32 {
    match d {
        Direction::Output => code(b"outp"),
        Direction::Input => code(b"inpt"),
    }
}

fn words(b: &[u8]) -> Vec<u32> {
    let (words, _) = b.as_chunks();
    words.iter().map(|c| u32::from_ne_bytes(*c)).collect()
}

/// `AudioValueRange` pairs (two doubles each).
fn ranges(b: &[u8]) -> Vec<(f64, f64)> {
    let (doubles, _) = b.as_chunks();
    let doubles: Vec<f64> = doubles.iter().map(|c| f64::from_ne_bytes(*c)).collect();
    let (pairs, _) = doubles.as_chunks();
    pairs.iter().map(|&[low, high]| (low, high)).collect()
}

fn word(h: &dyn Hal, object: u32, selector: u32, scope: u32) -> Option<u32> {
    words(&h.data(object, selector, scope)?).first().copied()
}

/// Channels of one direction, from the `AudioBufferList` of the stream configuration: a count, padding, then
/// (channels, byte size, pointer) for each buffer.
pub fn channels(h: &dyn Hal, object: u32, d: Direction) -> u32 {
    let Some(b) = h.data(object, STREAM_CONFIG, scope(d)) else {
        return 0;
    };
    let count = words(&b).first().copied().unwrap_or(0) as usize;
    let (buffers, _) = b.get(8..).unwrap_or(&[]).as_chunks::<16>();
    buffers
        .iter()
        .take(count)
        .map(|c| words(c)[0])
        .fold(0, u32::saturating_add)
}

fn kind(transport: Option<u32>) -> DeviceKind {
    const T: [(&[u8; 4], DeviceKind); 13] = [
        (b"bltn", DeviceKind::BuiltIn),
        (b"usb ", DeviceKind::Usb),
        (b"blue", DeviceKind::Bluetooth),
        (b"blea", DeviceKind::Bluetooth),
        (b"hdmi", DeviceKind::Hdmi),
        (b"dprt", DeviceKind::Hdmi),
        (b"thun", DeviceKind::External),
        (b"1394", DeviceKind::External),
        (b"pci ", DeviceKind::External),
        (b"airp", DeviceKind::External),
        (b"eavb", DeviceKind::External),
        (b"virt", DeviceKind::Virtual),
        (b"grup", DeviceKind::Virtual),
    ];
    T.iter()
        .find(|t| Some(code(t.0)) == transport)
        .map_or(DeviceKind::Unknown, |t| t.1)
}

/// The number of the device a saved id means now.
pub fn find(h: &dyn Hal, id: &str) -> Option<u32> {
    let uid = id.strip_prefix(PREFIX)?;
    words(&h.data(SYSTEM, DEVICES, GLOBAL)?)
        .into_iter()
        .find(|&o| h.text(o, UID).as_deref() == Some(uid))
}

pub fn default_device(h: &dyn Hal, d: Direction) -> Option<u32> {
    let sel = match d {
        Direction::Output => DEFAULT_OUT,
        Direction::Input => DEFAULT_IN,
    };
    word(h, SYSTEM, sel, GLOBAL).filter(|o| *o != 0)
}

/// Every device that has channels in this direction, in CoreAudio's order, with the internal speaker / microphone before other
/// built-in ones (a Mac can also have a built-in headphone socket or line input as a device of its own).
pub fn list(h: &dyn Hal, d: Direction) -> Option<Vec<DeviceInfo>> {
    let default = default_device(h, d);
    let mut v = Vec::new();
    for o in words(&h.data(SYSTEM, DEVICES, GLOBAL)?) {
        let off = |sel: u32, bad: u32| word(h, o, sel, GLOBAL) == Some(bad);
        if off(ALIVE, 0) || off(HIDDEN, 1) || channels(h, o, d) == 0 {
            continue;
        }
        // without a UID it could not be found again
        let Some(uid) = h.text(o, UID).filter(|u| !u.is_empty()) else {
            continue;
        };
        let source = word(h, o, SOURCE, scope(d));
        let role = match d {
            Direction::Output if source == Some(code(b"ispk")) => DeviceRole::Speaker,
            Direction::Input if source == Some(code(b"imic")) => DeviceRole::Microphone,
            _ => DeviceRole::Other,
        };
        v.push(DeviceInfo {
            name: h
                .text(o, NAME)
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| uid.clone()),
            id: format!("{PREFIX}{uid}"),
            backend: BACKEND,
            is_default: Some(o) == default,
            kind: kind(word(h, o, TRANSPORT, GLOBAL)),
            role,
            ..Default::default()
        });
    }
    v.sort_by_key(|i| !(i.kind == DeviceKind::BuiltIn && i.role != DeviceRole::Other));
    Some(v)
}

/// The usual rates and buffer sizes inside what the device says it can do. A device that does not say gets all of them: the
/// audio queue converts.
pub fn capabilities(h: &dyn Hal, object: u32) -> Capabilities {
    let pick = |usual: &[u32], r: Vec<(f64, f64)>| -> Vec<u32> {
        let ok: Vec<u32> = usual
            .iter()
            .copied()
            .filter(|v| {
                r.iter()
                    .any(|(lo, hi)| (*lo..=*hi).contains(&f64::from(*v)))
            })
            .collect();
        if ok.is_empty() {
            usual.to_vec()
        } else {
            ok
        }
    };
    let get = |sel| ranges(&h.data(object, sel, GLOBAL).unwrap_or_default());
    Capabilities {
        sample_rates: pick(&USUAL_RATES, get(RATES)),
        buffer_sizes: pick(&USUAL_BUFFERS, get(BUFFER_RANGE)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::labels::{arrange, Naming};
    use std::collections::HashMap;

    /// A stand-in for CoreAudio (NOT a Mac): the property values a test gives it.
    #[derive(Default)]
    struct Fake {
        data: HashMap<(u32, u32, u32), Vec<u8>>,
        text: HashMap<(u32, u32), String>,
    }
    impl Hal for Fake {
        fn data(&self, o: u32, s: u32, scope: u32) -> Option<Vec<u8>> {
            self.data.get(&(o, s, scope)).cloned()
        }
        fn text(&self, o: u32, s: u32) -> Option<String> {
            self.text.get(&(o, s)).cloned()
        }
    }
    fn bytes(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|w| w.to_ne_bytes()).collect()
    }
    impl Fake {
        fn set(&mut self, o: u32, s: u32, scope: u32, v: &[u32]) {
            self.data.insert((o, s, scope), bytes(v));
        }
        fn device(&mut self, o: u32, uid: &str, name: &str, t: &[u8; 4], out: u32, inp: u32) {
            self.text.insert((o, UID), uid.into());
            self.text.insert((o, NAME), name.into());
            self.set(o, TRANSPORT, GLOBAL, &[code(t)]);
            self.set(o, ALIVE, GLOBAL, &[1]);
            for (d, n) in [(Direction::Output, out), (Direction::Input, inp)] {
                // one interleaved buffer: count, padding, channels, bytes, pointer (2 words)
                let count = u32::from(n > 0);
                self.set(o, STREAM_CONFIG, scope(d), &[count, 0, n, 0, 0, 0]);
            }
        }
    }

    fn macbook() -> Fake {
        let mut f = Fake::default();
        f.set(SYSTEM, DEVICES, GLOBAL, &[70, 55, 48, 41]);
        f.device(
            70,
            "AppleUSBAudio:Focusrite:1",
            "Scarlett 2i2 USB",
            b"usb ",
            2,
            2,
        );
        f.device(
            55,
            "BuiltInHeadphoneOutputDevice",
            "External Headphones",
            b"bltn",
            2,
            0,
        );
        f.device(
            48,
            "BuiltInSpeakerDevice",
            "MacBook Pro Speakers",
            b"bltn",
            2,
            0,
        );
        f.device(
            41,
            "BuiltInMicrophoneDevice",
            "MacBook Pro Microphone",
            b"bltn",
            0,
            1,
        );
        f.set(55, SOURCE, scope(Direction::Output), &[code(b"hdpn")]);
        f.set(48, SOURCE, scope(Direction::Output), &[code(b"ispk")]);
        f.set(41, SOURCE, scope(Direction::Input), &[code(b"imic")]);
        f.set(SYSTEM, DEFAULT_OUT, GLOBAL, &[70]);
        f.set(SYSTEM, DEFAULT_IN, GLOBAL, &[41]);
        f
    }

    #[test]
    fn the_internal_speaker_and_microphone_are_found_by_what_they_are() {
        let f = macbook();
        let out = list(&f, Direction::Output).unwrap();
        let ids: Vec<&str> = out.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "coreaudio:BuiltInSpeakerDevice",
                "coreaudio:AppleUSBAudio:Focusrite:1",
                "coreaudio:BuiltInHeadphoneOutputDevice"
            ]
        );
        assert_eq!(out[1].kind, DeviceKind::Usb);
        assert!(out[1].is_default && !out[0].is_default);
        let shown = arrange(Naming::Mac, Direction::Output, &out);
        let labels: Vec<&str> = shown.iter().map(|l| l.label.as_str()).collect();
        assert!(shown.iter().all(|l| l.offered));
        assert_eq!(
            labels,
            ["Built-in Output", "Scarlett 2i2 USB", "External Headphones"]
        );
        assert_eq!(shown[0].info.id, "coreaudio:BuiltInSpeakerDevice");
        let inp = list(&f, Direction::Input).unwrap();
        assert_eq!(inp[0].id, "coreaudio:BuiltInMicrophoneDevice");
        assert!(inp[0].is_default);
        assert_eq!(inp.len(), 2, "the interface has inputs too");
        assert_eq!(channels(&f, 41, Direction::Input), 1);
        assert_eq!(find(&f, "coreaudio:BuiltInSpeakerDevice"), Some(48));
        assert_eq!(find(&f, "coreaudio:gone"), None);
        assert_eq!(default_device(&f, Direction::Output), Some(70));
    }

    #[test]
    fn a_mac_without_speakers_has_no_built_in_output_and_hidden_or_dead_devices_are_left_out() {
        let mut f = macbook();
        f.set(48, ALIVE, GLOBAL, &[0]);
        f.set(55, HIDDEN, GLOBAL, &[1]);
        let out = list(&f, Direction::Output).unwrap();
        assert_eq!(out.len(), 1);
        let shown = arrange(Naming::Mac, Direction::Output, &out);
        assert_eq!(shown[0].label, "Scarlett 2i2 USB");
        assert!(list(&Fake::default(), Direction::Output).is_none());
    }

    /// Every way of attaching a device CoreAudio knows, and one it does not: all are listed, in both directions.
    #[test]
    fn external_virtual_and_unknown_devices_are_all_listed() {
        let mut f = macbook();
        let more: [(&[u8; 4], &str, DeviceKind); 9] = [
            (b"usb ", "USB Microphone", DeviceKind::Usb),
            (b"thun", "Apollo Twin", DeviceKind::External),
            (b"blue", "AirPods Pro", DeviceKind::Bluetooth),
            (b"hdmi", "LG TV", DeviceKind::Hdmi),
            (b"dprt", "Studio Display", DeviceKind::Hdmi),
            (b"airp", "Living Room", DeviceKind::External),
            (b"virt", "BlackHole 2ch", DeviceKind::Virtual),
            (b"grup", "Aggregate Device", DeviceKind::Virtual),
            (b"ccwd", "iPhone Microphone", DeviceKind::Unknown),
        ];
        let mut ids = vec![48, 41];
        for (i, (t, name, _)) in more.iter().enumerate() {
            let o = 100 + i as u32;
            f.device(o, &format!("uid-{i}"), name, t, 2, 2);
            ids.push(o);
        }
        f.set(SYSTEM, DEVICES, GLOBAL, &ids);
        for d in [Direction::Output, Direction::Input] {
            let v = arrange(Naming::Mac, d, &list(&f, d).unwrap());
            assert_eq!(v.len(), 10);
            assert_eq!(
                Some(v[0].label.as_str()),
                crate::labels::expected(Naming::Mac, d)
            );
            for (l, (_, name, kind)) in v[1..].iter().zip(&more) {
                assert_eq!((l.label.as_str(), l.info.kind), (*name, *kind));
                assert!(l.offered && l.info.id.starts_with("coreaudio:uid-"));
            }
        }
    }

    #[test]
    fn rates_and_buffers_are_the_usual_ones_inside_the_devices_ranges() {
        let mut f = macbook();
        let r: Vec<u8> = [44100.0f64, 44100.0, 48000.0, 96000.0]
            .iter()
            .flat_map(|v| v.to_ne_bytes())
            .collect();
        f.data.insert((48, RATES, GLOBAL), r);
        let b: Vec<u8> = [15.0f64, 1024.0]
            .iter()
            .flat_map(|v| v.to_ne_bytes())
            .collect();
        f.data.insert((48, BUFFER_RANGE, GLOBAL), b);
        let c = capabilities(&f, 48);
        assert_eq!(c.sample_rates, [44100, 48000, 88200, 96000]);
        assert_eq!(c.buffer_sizes, [64, 128, 256, 512, 1024]);
        assert_eq!(capabilities(&f, 41).sample_rates, USUAL_RATES);
    }
}
