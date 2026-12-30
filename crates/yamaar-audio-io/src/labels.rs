//! What the two device boxes show: names and order of the devices, per operating system. Pure functions over what a back-end
//! reported ([`DeviceInfo`]), so every system's rules are tested on every system.
//!
//! * macOS: `Default Output`, `Built-in Output` / `No Input`, `Built-in Microphone`, then every other device in CoreAudio's order
//!   under CoreAudio's name (USB, interfaces, HDMI, Bluetooth, virtual, aggregate). The built-in entries are devices whose
//!   CoreAudio transport is "built-in".
//! * Windows: `Default Output`, then the Realtek speaker endpoint as `Speakers (Realtek (R) Audio)`, then the other endpoints
//!   under the names Windows gives them; the same for `No Input` and `Microphone (Realtek (R) Audio)`.
//! * Linux: `Default Output` / `No Input`, then every device in the back-end's order under the back-end's name.
//!
//! A label is only ever put on a device that was found. Nothing here makes a device up.

use crate::device::{DeviceInfo, DeviceKind, DeviceRole, Direction};

pub const DEFAULT_OUTPUT: &str = "Default Output";
pub const NO_INPUT: &str = "No Input";
pub const MAC_OUTPUT: &str = "Built-in Output";
pub const MAC_INPUT: &str = "Built-in Microphone";
pub const REALTEK_OUTPUT: &str = "Speakers (Realtek (R) Audio)";
pub const REALTEK_INPUT: &str = "Microphone (Realtek (R) Audio)";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Naming {
    /// The back-end's names in the back-end's order.
    #[default]
    Native,
    Mac,
    Windows,
}

/// The first entry of a box (it is not a device: the system default, or no input at all).
pub fn first_entry(d: Direction) -> &'static str {
    match d {
        Direction::Output => DEFAULT_OUTPUT,
        Direction::Input => NO_INPUT,
    }
}

/// The entry this system always has a place for, shown as unavailable while no such device exists.
pub fn expected(n: Naming, d: Direction) -> Option<&'static str> {
    match (n, d) {
        (Naming::Mac, Direction::Output) => Some(MAC_OUTPUT),
        (Naming::Mac, Direction::Input) => Some(MAC_INPUT),
        _ => None,
    }
}

/// A device with the name it is shown under and whether the box offers it.
#[derive(Clone, Debug, PartialEq)]
pub struct Labelled {
    pub info: DeviceInfo,
    pub label: String,
    pub offered: bool,
}

/// True when the endpoint belongs to a Realtek codec inside the computer: the adapter is Realtek by name or by PCI/HDA vendor
/// id (10EC). A Realtek USB dongle, or a virtual device that calls itself Realtek, is a different device and keeps its own name.
fn is_realtek(d: &DeviceInfo) -> bool {
    let a = d.adapter.to_ascii_uppercase();
    (a.contains("REALTEK") || a.contains("VEN_10EC"))
        && !matches!(
            d.kind,
            DeviceKind::Usb | DeviceKind::Bluetooth | DeviceKind::Virtual
        )
        && !a.contains("USB")
}

/// Names and orders one direction's devices.
pub fn arrange(n: Naming, dir: Direction, list: &[DeviceInfo]) -> Vec<Labelled> {
    let real = list.iter().filter(|d| d.kind != DeviceKind::DefaultAlias);
    let mut out: Vec<Labelled> = real
        .map(|d| Labelled {
            info: d.clone(),
            label: d.name.clone(),
            offered: d.kind != DeviceKind::Pseudo,
        })
        .collect();
    match n {
        Naming::Native => {}
        Naming::Mac => {
            // the first built-in one is the built-in device (the back-end puts the internal speaker / microphone first)
            let first = out.iter().position(|l| l.info.kind == DeviceKind::BuiltIn);
            if let (Some(i), Some(label)) = (first, expected(n, dir)) {
                let mut l = out.remove(i);
                l.label = label.into();
                out.insert(0, l);
            }
        }
        Naming::Windows => {
            let (role, label, plain) = match dir {
                Direction::Output => (DeviceRole::Speaker, REALTEK_OUTPUT, "SPEAKER"),
                Direction::Input => (DeviceRole::Microphone, REALTEK_INPUT, "MICROPHONE ("),
            };
            let fits = |l: &Labelled| l.info.role == role && is_realtek(&l.info);
            // several can fit (a microphone array next to a microphone socket): the plainly named one, else the default, else the first
            let best = out
                .iter()
                .position(|l| fits(l) && l.info.name.to_uppercase().starts_with(plain))
                .or_else(|| out.iter().position(|l| fits(l) && l.info.is_default))
                .or_else(|| out.iter().position(fits));
            if let Some(i) = best {
                let mut l = out.remove(i);
                l.label = label.into();
                out.insert(0, l);
            }
        }
    }
    tell_apart(&mut out);
    out
}

/// Two devices with the same name (two equal interfaces) get " (2)", " (3)"... so that they can be told apart.
fn tell_apart(list: &mut [Labelled]) {
    for i in 1..list.len() {
        let base = list[i].info.name.clone();
        if list[i].label != base {
            continue;
        }
        let same = list[..i]
            .iter()
            .filter(|l| l.info.name == base && l.label.starts_with(&base))
            .count();
        if same > 0 {
            list[i].label = format!("{base} ({})", same + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(id: &str, name: &str, kind: DeviceKind, role: DeviceRole, adapter: &str) -> DeviceInfo {
        DeviceInfo {
            id: id.into(),
            name: name.into(),
            backend: "t",
            kind,
            role,
            adapter: adapter.into(),
            ..Default::default()
        }
    }
    fn offered(v: &[Labelled]) -> Vec<(&str, &str)> {
        v.iter()
            .filter(|l| l.offered)
            .map(|l| (l.info.id.as_str(), l.label.as_str()))
            .collect()
    }
    use DeviceKind as K;
    use DeviceRole as R;
    use Direction::{Input, Output};

    #[test]
    fn mac_puts_the_built_in_device_first_and_offers_every_other_one() {
        let list = [
            d("usb", "Scarlett 2i2", K::Usb, R::Other, ""),
            d("spk", "MacBook Pro Speakers", K::BuiltIn, R::Speaker, ""),
            d("hp", "External Headphones", K::BuiltIn, R::Other, ""),
        ];
        assert_eq!(
            offered(&arrange(Naming::Mac, Output, &list)),
            [
                ("spk", "Built-in Output"),
                ("usb", "Scarlett 2i2"),
                ("hp", "External Headphones"),
            ]
        );
        let mics = [
            d("bt", "AirPods", K::Bluetooth, R::Other, ""),
            d(
                "mic",
                "MacBook Pro Microphone",
                K::BuiltIn,
                R::Microphone,
                "",
            ),
        ];
        let v = arrange(Naming::Mac, Input, &mics);
        assert_eq!(
            offered(&v),
            [("mic", "Built-in Microphone"), ("bt", "AirPods")]
        );
    }

    #[test]
    fn mac_without_a_built_in_device_gives_nobody_its_name() {
        let list = [d("usb", "Built-in Lookalike", K::Usb, R::Other, "")];
        assert_eq!(
            offered(&arrange(Naming::Mac, Output, &list)),
            [("usb", "Built-in Lookalike")]
        );
        assert_eq!(expected(Naming::Mac, Output), Some("Built-in Output"));
        assert_eq!(expected(Naming::Mac, Input), Some("Built-in Microphone"));
        assert_eq!(expected(Naming::Windows, Output), None);
        assert_eq!(expected(Naming::Native, Input), None);
    }

    #[test]
    fn windows_puts_the_realtek_endpoint_first_under_the_exact_name() {
        let rt = "Realtek(R) Audio|HDAUDIO\\FUNC_01&VEN_10EC&DEV_0257";
        let list = [
            d(
                "a",
                "DELL U2720Q (Intel Display Audio)",
                K::Hdmi,
                R::Other,
                "Intel Display Audio",
            ),
            d(
                "b",
                "Realtek Digital Output (Realtek(R) Audio)",
                K::Unknown,
                R::Other,
                rt,
            ),
            d(
                "c",
                "Speakers (Realtek(R) Audio)",
                K::Unknown,
                R::Speaker,
                rt,
            ),
            d(
                "e",
                "Speakers (USB Audio CODEC)",
                K::Usb,
                R::Speaker,
                "USB Audio CODEC",
            ),
        ];
        assert_eq!(
            offered(&arrange(Naming::Windows, Output, &list)),
            [
                ("c", "Speakers (Realtek (R) Audio)"),
                ("a", "DELL U2720Q (Intel Display Audio)"),
                ("b", "Realtek Digital Output (Realtek(R) Audio)"),
                ("e", "Speakers (USB Audio CODEC)"),
            ]
        );
        let mics = [
            d(
                "arr",
                "Microphone Array (Realtek(R) Audio)",
                K::Unknown,
                R::Microphone,
                rt,
            ),
            d(
                "mic",
                "Microphone (Realtek(R) Audio)",
                K::Unknown,
                R::Microphone,
                rt,
            ),
        ];
        assert_eq!(
            offered(&arrange(Naming::Windows, Input, &mics)),
            [
                ("mic", "Microphone (Realtek (R) Audio)"),
                ("arr", "Microphone Array (Realtek(R) Audio)"),
            ]
        );
    }

    #[test]
    fn realtek_is_recognised_by_hardware_not_by_the_shown_name() {
        // a translated Windows, a generic driver name, but the codec's vendor id
        let de = [d(
            "x",
            "Lautsprecher (High Definition Audio-Gerät)",
            K::Unknown,
            R::Speaker,
            "High Definition Audio-Gerät|HDAUDIO\\FUNC_01&VEN_10EC&DEV_0887",
        )];
        assert_eq!(
            offered(&arrange(Naming::Windows, Output, &de)),
            [("x", REALTEK_OUTPUT)]
        );
        // a device somebody renamed to look like it, a USB dongle with a Realtek chip, and no Realtek at all
        let not = [
            d(
                "1",
                "Speakers (Realtek(R) Audio)",
                K::Unknown,
                R::Speaker,
                "Virtual Cable",
            ),
            d(
                "2",
                "Speakers (Realtek USB Audio)",
                K::Usb,
                R::Speaker,
                "Realtek USB Audio",
            ),
            d(
                "3",
                "Speakers (Conexant)",
                K::Unknown,
                R::Speaker,
                "Conexant SmartAudio|VEN_14F1",
            ),
        ];
        let v = arrange(Naming::Windows, Output, &not);
        assert!(v.iter().all(|l| l.label == l.info.name), "{v:?}");
    }

    #[test]
    fn linux_keeps_names_and_order_and_hides_only_what_is_not_a_device() {
        let list = [
            d("null", "Discard all samples", K::Pseudo, R::Other, ""),
            d(
                "p1",
                "Built-in Audio Analog Stereo",
                K::BuiltIn,
                R::Other,
                "",
            ),
            d("def", "Default ALSA Output", K::DefaultAlias, R::Other, ""),
            d("p2", "Scarlett 2i2 USB", K::Usb, R::Other, ""),
            d("p3", "HDMI / DisplayPort", K::Hdmi, R::Other, ""),
            d("p4", "Scarlett 2i2 USB", K::Usb, R::Other, ""),
        ];
        assert_eq!(
            offered(&arrange(Naming::Native, Output, &list)),
            [
                ("p1", "Built-in Audio Analog Stereo"),
                ("p2", "Scarlett 2i2 USB"),
                ("p3", "HDMI / DisplayPort"),
                ("p4", "Scarlett 2i2 USB (2)"),
            ]
        );
    }
}
