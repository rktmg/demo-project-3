//! Windows device discovery: what the endpoint properties mean. Pure, so it is tested on every system; the COM calls are in
//! `mmdevice.rs`.
//!
//! Identity is the endpoint id string (`{0.0.0.00000000}.{guid}`), which Windows keeps across restarts and reconnections. The
//! winmm device number changes whenever a device comes or goes and is only looked up at the moment a device is opened.

use crate::device::{DeviceInfo, DeviceKind, DeviceRole};

pub const BACKEND: &str = "winmm";
/// Ids made from an endpoint id.
pub const ENDPOINT: &str = "winmm:ep:";

/// One active endpoint as Windows describes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Endpoint {
    pub id: String,
    /// "Speakers (Realtek(R) Audio)"
    pub friendly: Option<String>,
    /// "Realtek(R) Audio"
    pub adapter: Option<String>,
    /// "HDAUDIO", "USB", "BTHENUM"...
    pub enumerator: Option<String>,
    /// "{1}.HDAUDIO\FUNC_01&VEN_10EC&DEV_0257...", when Windows has it
    pub hardware: Option<String>,
    /// `EndpointFormFactor`
    pub form: Option<u32>,
    pub is_default: bool,
}

pub fn describe(e: &Endpoint) -> DeviceInfo {
    let bus = format!(
        "{} {}",
        e.enumerator.as_deref().unwrap_or(""),
        e.hardware.as_deref().unwrap_or("")
    )
    .to_uppercase();
    let kind = if e.form == Some(9) {
        DeviceKind::Hdmi
    } else if bus.contains("USB") {
        DeviceKind::Usb
    } else if bus.contains("BTH") {
        DeviceKind::Bluetooth
    } else if bus.contains("ROOT") {
        DeviceKind::Virtual
    } else {
        DeviceKind::Unknown
    };
    DeviceInfo {
        id: format!("{ENDPOINT}{}", e.id),
        name: e
            .friendly
            .clone()
            .filter(|n| !n.trim().is_empty())
            .or_else(|| e.adapter.clone())
            .unwrap_or_else(|| e.id.clone()),
        backend: BACKEND,
        is_default: e.is_default,
        kind,
        role: match e.form {
            Some(1) => DeviceRole::Speaker,
            Some(4) => DeviceRole::Microphone,
            _ => DeviceRole::Other,
        },
        adapter: format!(
            "{}|{}",
            e.adapter.as_deref().unwrap_or(""),
            e.hardware.as_deref().unwrap_or("")
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::Direction;
    use crate::labels::{arrange, Naming};

    fn ep(id: &str, friendly: &str, adapter: &str, en: &str, hw: &str, form: u32) -> Endpoint {
        Endpoint {
            id: id.into(),
            friendly: Some(friendly.into()),
            adapter: Some(adapter.into()),
            enumerator: Some(en.into()),
            hardware: (!hw.is_empty()).then(|| hw.into()),
            form: Some(form),
            is_default: false,
        }
    }

    /// Property values as Windows documents them, written by hand (no Windows computer was available).
    #[test]
    fn realtek_is_found_by_adapter_and_form_and_others_keep_windows_names() {
        let list: Vec<DeviceInfo> = [
            ep(
                "{0}.{a}",
                "LG HDR 4K (NVIDIA High Definition Audio)",
                "NVIDIA High Definition Audio",
                "HDAUDIO",
                "{1}.HDAUDIO\\FUNC_01&VEN_10DE",
                9,
            ),
            ep(
                "{0}.{b}",
                "Speakers (Realtek(R) Audio)",
                "Realtek(R) Audio",
                "HDAUDIO",
                "{1}.HDAUDIO\\FUNC_01&VEN_10EC",
                1,
            ),
            ep(
                "{0}.{c}",
                "Headphones (Realtek USB Audio)",
                "Realtek USB Audio",
                "USB",
                "",
                3,
            ),
        ]
        .iter()
        .map(describe)
        .collect();
        assert_eq!(list[1].id, "winmm:ep:{0}.{b}");
        assert_eq!(
            [list[0].kind, list[1].kind, list[2].kind],
            [DeviceKind::Hdmi, DeviceKind::Unknown, DeviceKind::Usb]
        );
        let labels: Vec<String> = arrange(Naming::Windows, Direction::Output, &list)
            .into_iter()
            .map(|l| l.label)
            .collect();
        assert_eq!(
            labels,
            [
                "Speakers (Realtek (R) Audio)",
                "LG HDR 4K (NVIDIA High Definition Audio)",
                "Headphones (Realtek USB Audio)"
            ]
        );
    }

    #[test]
    fn an_endpoint_without_a_name_is_shown_under_what_is_known() {
        let mut e = ep("{0}.{x}", " ", "USB Codec", "USB", "", 10);
        assert_eq!(describe(&e).name, "USB Codec");
        e.adapter = None;
        assert_eq!(describe(&e).name, "{0}.{x}");
    }
}
