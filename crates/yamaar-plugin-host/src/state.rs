//! CP09b step 5: plug-in state. `PluginState` is what the host keeps for one plug-in: the component's state, the controller's
//! state (when the plug-in has one that saves), and the class id it belongs to. It is stored with a checksum so a damaged or
//! foreign blob is refused instead of being handed to a plug-in.
//!
//! Container (all integers little endian): `"YAMPLG01"`, class id (16), component length (u32), controller length (u32,
//! `0xFFFF_FFFF` = none), component bytes, controller bytes, CRC-32 of everything before it.
//!
//! This is OUR format. The original keeps JUCE's own plug-in state blob in the project; its layout is not read here, so a
//! setting saved by the original is kept untouched in the project but cannot be applied by this build (and the reverse).

use crate::base64;
use crate::vst3::abi::Tuid;

const MAGIC: &[u8; 8] = b"YAMPLG01";
/// Largest state (component or controller) accepted, in bytes.
pub const MAX_STATE_BYTES: usize = 64 << 20;
const NONE: u32 = u32::MAX;
const HEADER: usize = 8 + 16 + 4 + 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginState {
    pub class_id: Tuid,
    pub component: Vec<u8>,
    pub controller: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateError {
    NotBase64,
    TooShort,
    BadMagic,
    /// A length field disagrees with the size of the data, or is above `MAX_STATE_BYTES`.
    BadLength,
    BadChecksum,
}

impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            StateError::NotBase64 => "the saved settings are not valid base64",
            StateError::TooShort => "the saved settings are too short",
            StateError::BadMagic => "the saved settings are not in this program's plug-in format",
            StateError::BadLength => "the saved settings have an impossible size",
            StateError::BadChecksum => "the saved settings are damaged (checksum)",
        })
    }
}

/// CRC-32 (IEEE, reflected), table-less.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for b in data {
        crc ^= *b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// Whether decoded settings start with this program's plug-in container marker (as opposed to another program's blob).
pub fn has_our_marker(bytes: &[u8]) -> bool {
    bytes.len() >= MAGIC.len() && &bytes[..MAGIC.len()] == MAGIC
}

impl PluginState {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(
            HEADER + self.component.len() + self.controller.as_ref().map_or(0, |c| c.len()) + 4,
        );
        v.extend_from_slice(MAGIC);
        v.extend_from_slice(&self.class_id);
        v.extend_from_slice(&(self.component.len() as u32).to_le_bytes());
        v.extend_from_slice(
            &self
                .controller
                .as_ref()
                .map_or(NONE, |c| c.len() as u32)
                .to_le_bytes(),
        );
        v.extend_from_slice(&self.component);
        if let Some(c) = &self.controller {
            v.extend_from_slice(c);
        }
        let crc = crc32(&v);
        v.extend_from_slice(&crc.to_le_bytes());
        v
    }

    pub fn from_bytes(b: &[u8]) -> Result<PluginState, StateError> {
        if b.len() < HEADER + 4 {
            return Err(StateError::TooShort);
        }
        if &b[..8] != MAGIC {
            return Err(StateError::BadMagic);
        }
        let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let (comp_len, ctrl_len) = (u32_at(24) as usize, u32_at(28));
        let ctrl_bytes = if ctrl_len == NONE {
            0
        } else {
            ctrl_len as usize
        };
        if comp_len > MAX_STATE_BYTES
            || ctrl_bytes > MAX_STATE_BYTES
            || HEADER + comp_len + ctrl_bytes + 4 != b.len()
        {
            return Err(StateError::BadLength);
        }
        let body = b.len() - 4;
        if crc32(&b[..body]) != u32_at(body) {
            return Err(StateError::BadChecksum);
        }
        let mut class_id = [0u8; 16];
        class_id.copy_from_slice(&b[8..24]);
        Ok(PluginState {
            class_id,
            component: b[HEADER..HEADER + comp_len].to_vec(),
            controller: (ctrl_len != NONE).then(|| b[HEADER + comp_len..body].to_vec()),
        })
    }

    /// The text kept in the project file.
    pub fn to_base64(&self) -> String {
        base64::encode(&self.to_bytes())
    }

    pub fn from_base64(text: &str) -> Result<PluginState, StateError> {
        PluginState::from_bytes(&base64::decode(text).ok_or(StateError::NotBase64)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> PluginState {
        PluginState {
            class_id: *b"0123456789abcdef",
            component: vec![1, 2, 3, 4, 5],
            controller: Some(vec![9, 8]),
        }
    }

    #[test]
    fn crc32_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn round_trips_through_bytes_and_base64() {
        let s = sample();
        assert_eq!(PluginState::from_bytes(&s.to_bytes()).unwrap(), s);
        assert_eq!(PluginState::from_base64(&s.to_base64()).unwrap(), s);
        let none = PluginState {
            controller: None,
            ..sample()
        };
        assert_eq!(
            PluginState::from_bytes(&none.to_bytes()).unwrap(),
            none,
            "no controller state is not the same as an empty one"
        );
        let empty = PluginState {
            controller: Some(Vec::new()),
            component: Vec::new(),
            ..sample()
        };
        assert_eq!(PluginState::from_bytes(&empty.to_bytes()).unwrap(), empty);
    }

    #[test]
    fn every_single_damaged_byte_is_found() {
        let good = sample().to_bytes();
        for i in 0..good.len() {
            let mut bad = good.clone();
            bad[i] ^= 0x10;
            assert!(PluginState::from_bytes(&bad).is_err(), "byte {i}");
        }
    }

    #[test]
    fn truncated_extended_foreign_and_text_input_is_refused() {
        let good = sample().to_bytes();
        for n in 0..good.len() {
            assert!(PluginState::from_bytes(&good[..n]).is_err(), "cut at {n}");
        }
        let mut longer = good.clone();
        longer.push(0);
        assert_eq!(PluginState::from_bytes(&longer), Err(StateError::BadLength));
        assert_eq!(
            PluginState::from_bytes(&[7u8; 64]),
            Err(StateError::BadMagic)
        );
        assert_eq!(
            PluginState::from_base64("not base64!"),
            Err(StateError::NotBase64)
        );
        assert_eq!(PluginState::from_base64(""), Err(StateError::TooShort));
        // a length field that promises more than the data holds (and than the limit)
        let mut lie = good.clone();
        lie[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(PluginState::from_bytes(&lie), Err(StateError::BadLength));
    }
}
