//! Pure helpers for the Windows and macOS MIDI back-ends (kept portable so they are unit tested on any host).
#![allow(dead_code)]

/// The raw bytes of a WinMM short message (`dwParam1` of `MIM_DATA`: status | data1 << 8 | data2 << 16).
/// Returns the three bytes and how many of them belong to the message (0 = not a message we forward).
pub fn short_message_bytes(packed: u32) -> ([u8; 3], usize) {
    let b = [packed as u8, (packed >> 8) as u8, (packed >> 16) as u8];
    let len = match b[0] {
        0x00..=0x7F => 0,
        0x80..=0xBF | 0xE0..=0xEF => 3,
        0xC0..=0xDF => 2,
        0xF1 | 0xF3 => 2,
        0xF2 => 3,
        0xF6 | 0xF8..=0xFF => 1,
        _ => 0, // 0xF0 / 0xF4 / 0xF5 / 0xF7: system exclusive and undefined, not forwarded
    };
    (b, len)
}

/// Port ids from device names: the name itself, with "#2", "#3" ... appended to repeated names so every id is unique.
pub fn unique_ids(names: &[String]) -> Vec<String> {
    let mut seen: Vec<(&str, usize)> = Vec::new();
    names
        .iter()
        .map(|n| match seen.iter_mut().find(|(s, _)| *s == n.as_str()) {
            Some((_, count)) => {
                *count += 1;
                format!("{n}#{count}")
            }
            None => {
                seen.push((n.as_str(), 1));
                n.clone()
            }
        })
        .collect()
}

/// Offset of the packet after the one at `offset` in a CoreMIDI packet list, where the packet's data is `length` bytes.
/// A packet is an 8-byte time stamp, a 2-byte length and the data; on ARM `MIDIPacketNext` rounds up to 4 bytes.
pub fn next_packet_offset(offset: usize, length: usize, align4: bool) -> usize {
    let end = offset + 10 + length;
    if align4 {
        (end + 3) & !3
    } else {
        end
    }
}

/// A short message as WinMM's `midiOutShortMsg` takes it (status | data1 << 8 | data2 << 16). `None` for anything that is
/// not a complete short message (empty, a data byte first, system exclusive, too few bytes).
pub fn pack_short_message(bytes: &[u8]) -> Option<u32> {
    let status = *bytes.first()?;
    let len = match status {
        0x80..=0xBF | 0xE0..=0xEF => 3,
        0xC0..=0xDF => 2,
        0xF1 | 0xF3 => 2,
        0xF2 => 3,
        0xF6 | 0xF8..=0xFF => 1,
        _ => return None,
    };
    if bytes.len() < len {
        return None;
    }
    let b = |i: usize| bytes.get(i).copied().unwrap_or(0) as u32;
    Some(b(0) | b(1) << 8 | b(2) << 16)
}

/// A CoreMIDI packet list holding one packet: u32 packet count (1), u64 time stamp (0 = now), u16 length, the data.
pub fn packet_list(bytes: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(14 + bytes.len());
    v.extend_from_slice(&1u32.to_ne_bytes());
    v.extend_from_slice(&0u64.to_ne_bytes());
    v.extend_from_slice(&(bytes.len() as u16).to_ne_bytes());
    v.extend_from_slice(bytes);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_messages_have_the_right_length() {
        assert_eq!(short_message_bytes(0x0040_3C90), ([0x90, 0x3C, 0x40], 3));
        assert_eq!(short_message_bytes(0x0000_05C0).1, 2); // program change
        assert_eq!(short_message_bytes(0x0000_4DD0).1, 2); // channel pressure
        assert_eq!(short_message_bytes(0x0000_0000E0).1, 3); // pitch bend
        assert_eq!(short_message_bytes(0x0000_00F8).1, 1); // clock
        assert_eq!(short_message_bytes(0x0000_00F0).1, 0); // sysex start
        assert_eq!(short_message_bytes(0x0000_3C00).1, 0); // data byte first
    }

    #[test]
    fn short_messages_are_packed_for_winmm() {
        assert_eq!(pack_short_message(&[0x90, 0x3C, 0x40]), Some(0x0040_3C90));
        assert_eq!(pack_short_message(&[0xC1, 0x05]), Some(0x0000_05C1));
        assert_eq!(pack_short_message(&[0xF8]), Some(0xF8));
        assert_eq!(
            pack_short_message(&[0x90, 0x3C]),
            None,
            "a note-on needs three bytes"
        );
        assert_eq!(
            pack_short_message(&[0xF0, 0x01, 0xF7]),
            None,
            "sysex is not sent"
        );
        assert_eq!(pack_short_message(&[0x3C]), None);
        assert_eq!(pack_short_message(&[]), None);
    }

    #[test]
    fn a_packet_list_has_the_coremidi_layout() {
        let l = packet_list(&[0x90, 0x3C, 0x40]);
        assert_eq!(l.len(), 4 + 8 + 2 + 3);
        assert_eq!(&l[0..4], &1u32.to_ne_bytes());
        assert_eq!(&l[4..12], &[0u8; 8]);
        assert_eq!(&l[12..14], &3u16.to_ne_bytes());
        assert_eq!(&l[14..], &[0x90, 0x3C, 0x40]);
    }

    #[test]
    fn repeated_names_get_numbered_ids() {
        let n: Vec<String> = ["Keys", "Pad", "Keys", "Keys"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(unique_ids(&n), ["Keys", "Pad", "Keys#2", "Keys#3"]);
    }

    #[test]
    fn packet_offsets_follow_coremidi_layout() {
        assert_eq!(next_packet_offset(4, 3, false), 17);
        assert_eq!(next_packet_offset(4, 3, true), 20);
        assert_eq!(next_packet_offset(4, 2, true), 16);
    }
}
