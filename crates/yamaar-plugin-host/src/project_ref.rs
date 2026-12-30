//! CP09b step 5: how a hosted plug-in is recorded in a project: the `plugin` object of an effect (keys `identifier`,
//! `description`, `manufacturer`, `format`, `instrument`, `state`, as the original writes them). Only those keys are read or
//! written; any other key in the object, and everything else in the effect, is left as it is.
//!
//! `state` here is base64 of `PluginState` (our container). A `state` written by the original (JUCE's own blob) is reported
//! as `Foreign`: it is kept in the project byte for byte, but this build cannot apply it. The reverse also holds: the original
//! cannot use a state written here. Identifiers are our own (`<format>-<name>-<class id hex>`); the original's hash is not
//! reproduced, so the same plug-in is not recognised across the two programs by identifier.

use crate::base64;
use crate::state::{has_our_marker, PluginState, StateError};
use crate::vst3::abi::{tuid_hex, Tuid};
use yamaar_core::plugin_formats::Format;
use yamaar_core::{Obj, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostedPluginRef {
    pub identifier: String,
    pub description: String,
    pub manufacturer: String,
    pub format: String,
    pub instrument: bool,
    /// Base64 text as stored; empty = no saved state.
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StateRead {
    None,
    Ours(PluginState),
    /// Present but not in this program's format (for example written by the original program). Kept, not applied.
    Foreign,
    /// In this program's format (or meant to be) but broken.
    Damaged(StateError),
}

fn text(o: &Obj, key: &str) -> String {
    o.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

impl HostedPluginRef {
    /// The record for a freshly added VST3 plug-in (no state yet).
    pub fn new(
        name: &str,
        class_id: &Tuid,
        manufacturer: &str,
        instrument: bool,
    ) -> HostedPluginRef {
        Self::of_format(Format::Vst3, name, class_id, manufacturer, instrument)
    }
    pub fn of_format(
        format: Format,
        name: &str,
        class_id: &Tuid,
        manufacturer: &str,
        instrument: bool,
    ) -> HostedPluginRef {
        HostedPluginRef {
            identifier: format!("{}-{}-{}", format.name(), name, tuid_hex(class_id)),
            description: name.to_string(),
            manufacturer: manufacturer.to_string(),
            format: format.name().to_string(),
            instrument,
            state: String::new(),
        }
    }

    /// Reads the `plugin` object of an effect's raw fields; `None` when there is none (or it is not an object).
    pub fn read(effect_raw: &Obj) -> Option<HostedPluginRef> {
        let o = effect_raw.get("plugin")?.as_obj()?;
        Some(HostedPluginRef {
            identifier: text(o, "identifier"),
            description: text(o, "description"),
            manufacturer: text(o, "manufacturer"),
            format: text(o, "format"),
            instrument: o.get("instrument").is_some_and(|v| v.bool_or(false)),
            state: text(o, "state"),
        })
    }

    /// Writes the six keys into the effect's `plugin` object (made if missing); other keys of that object stay.
    pub fn write(&self, effect_raw: &mut Obj) {
        let mut o = effect_raw
            .get("plugin")
            .and_then(Value::as_obj)
            .cloned()
            .unwrap_or_default();
        o.set("identifier", self.identifier.as_str().into());
        o.set("description", self.description.as_str().into());
        o.set("manufacturer", self.manufacturer.as_str().into());
        o.set("format", self.format.as_str().into());
        o.set("instrument", self.instrument.into());
        o.set("state", self.state.as_str().into());
        effect_raw.set("plugin", Value::Obj(o));
    }

    /// The class id this record names, when it is one of ours (`<format>-<name>-<32 hex digits>`).
    pub fn class_id(&self) -> Option<Tuid> {
        let hex = self.identifier.rsplit('-').next()?;
        if hex.len() != 32 || !hex.is_ascii() {
            return None;
        }
        let mut id = [0u8; 16];
        for (i, b) in id.iter_mut().enumerate() {
            *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
        }
        Some(id)
    }

    pub fn set_state(&mut self, s: &PluginState) {
        self.state = s.to_base64();
    }

    pub fn read_state(&self) -> StateRead {
        if self.state.is_empty() {
            return StateRead::None;
        }
        let Some(bytes) = base64::decode(&self.state) else {
            return StateRead::Damaged(StateError::NotBase64);
        };
        if !has_our_marker(&bytes) {
            return StateRead::Foreign;
        }
        match PluginState::from_bytes(&bytes) {
            Ok(s) => StateRead::Ours(s),
            Err(e) => StateRead::Damaged(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CID: Tuid = *b"YamAarTestGain01";

    #[test]
    fn identifier_names_the_class_and_parses_back() {
        let r = HostedPluginRef::new("Test Gain", &CID, "YamAar Test", false);
        assert_eq!(r.class_id(), Some(CID));
        let juce_like = HostedPluginRef {
            identifier: "VST3-Serum-1a2b3c4d-5e6f7a8b".into(),
            ..r.clone()
        };
        assert_eq!(juce_like.class_id(), None);
        let odd = HostedPluginRef {
            identifier: "VST3-é-zz".into(),
            ..r
        };
        assert_eq!(odd.class_id(), None);
    }

    #[test]
    fn write_keeps_other_keys_and_read_returns_what_was_written() {
        let mut fx = Obj::new();
        let mut old = Obj::new();
        old.set("futureKey", Value::Num(7.0));
        old.set("state", "".into());
        fx.set("plugin", Value::Obj(old));
        fx.set("other", Value::Num(1.0));
        let mut r = HostedPluginRef::new("G", &CID, "M", true);
        r.set_state(&PluginState {
            class_id: CID,
            component: vec![1, 2],
            controller: None,
        });
        r.write(&mut fx);
        assert_eq!(fx.get("other"), Some(&Value::Num(1.0)));
        assert_eq!(
            fx.get("plugin").unwrap().as_obj().unwrap().get("futureKey"),
            Some(&Value::Num(7.0))
        );
        assert_eq!(HostedPluginRef::read(&fx), Some(r));
        assert_eq!(HostedPluginRef::read(&Obj::new()), None);
    }

    #[test]
    fn state_kinds_are_told_apart() {
        let mut r = HostedPluginRef::new("G", &CID, "M", false);
        assert_eq!(r.read_state(), StateRead::None);
        let s = PluginState {
            class_id: CID,
            component: vec![5],
            controller: Some(vec![6]),
        };
        r.set_state(&s);
        assert_eq!(r.read_state(), StateRead::Ours(s.clone()));
        r.state = base64::encode(b"not our container at all, e.g. a JUCE blob");
        assert_eq!(r.read_state(), StateRead::Foreign);
        let mut broken = s.to_bytes();
        let n = broken.len();
        broken[n - 6] ^= 1;
        r.state = base64::encode(&broken);
        assert_eq!(r.read_state(), StateRead::Damaged(StateError::BadChecksum));
        r.state = "***".into();
        assert_eq!(r.read_state(), StateRead::Damaged(StateError::NotBase64));
    }
}
