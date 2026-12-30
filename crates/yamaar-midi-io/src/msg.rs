//! MIDI byte stream -> channel voice messages.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Message {
    pub status: u8,
    pub d1: u8,
    pub d2: u8,
}

impl Message {
    pub fn new(status: u8, d1: u8, d2: u8) -> Message {
        Message { status, d1, d2 }
    }
    pub fn channel(&self) -> u8 {
        self.status & 0x0f
    }
    /// A note-on with velocity 0 is a note-off, as the MIDI spec says.
    pub fn is_note_on(&self) -> bool {
        self.status & 0xf0 == 0x90 && self.d2 > 0
    }
    pub fn is_note_off(&self) -> bool {
        self.status & 0xf0 == 0x80 || (self.status & 0xf0 == 0x90 && self.d2 == 0)
    }
}

/// Incremental parser. Real-time bytes (0xF8..) never disturb running status; SysEx and system-common messages are
/// skipped (they are not channel messages); stray data bytes without a status are dropped.
#[derive(Default)]
pub struct Parser {
    status: u8,
    data: [u8; 2],
    have: usize,
    in_sysex: bool,
}

impl Parser {
    pub fn new() -> Parser {
        Parser::default()
    }

    pub fn push(&mut self, b: u8) -> Option<Message> {
        if b >= 0xf8 {
            return None;
        }
        if b >= 0x80 {
            self.have = 0;
            self.in_sysex = b == 0xf0;
            self.status = if b < 0xf0 { b } else { 0 };
            return None;
        }
        if self.in_sysex || self.status == 0 {
            return None;
        }
        let need = if matches!(self.status & 0xf0, 0xc0 | 0xd0) {
            1
        } else {
            2
        };
        self.data[self.have] = b;
        self.have += 1;
        if self.have < need {
            return None;
        }
        self.have = 0;
        Some(Message::new(
            self.status,
            self.data[0],
            if need == 2 { self.data[1] } else { 0 },
        ))
    }

    pub fn push_all(&mut self, bytes: &[u8], mut out: impl FnMut(Message)) {
        for &b in bytes {
            if let Some(m) = self.push(b) {
                out(m);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(bytes: &[u8]) -> Vec<Message> {
        let mut p = Parser::new();
        let mut v = Vec::new();
        p.push_all(bytes, |m| v.push(m));
        v
    }

    #[test]
    fn note_on_and_off_carry_note_velocity_and_channel() {
        let v = parse(&[0x93, 60, 100, 0x83, 60, 64]);
        assert_eq!(v, [Message::new(0x93, 60, 100), Message::new(0x83, 60, 64)]);
        assert!(v[0].is_note_on() && v[1].is_note_off());
        assert_eq!(v[0].channel(), 3);
    }

    #[test]
    fn velocity_zero_note_on_is_a_note_off() {
        let m = parse(&[0x90, 61, 0])[0];
        assert!(m.is_note_off() && !m.is_note_on());
    }

    #[test]
    fn running_status_and_split_packets_work() {
        let v = parse(&[0x90, 60, 100, 62, 90, 64]);
        assert_eq!(
            v,
            [Message::new(0x90, 60, 100), Message::new(0x90, 62, 90)],
            "an unfinished message is not emitted"
        );
        let mut p = Parser::new();
        let mut out = Vec::new();
        for b in [0x90u8, 60, 100] {
            p.push_all(&[b], |m| out.push(m));
        }
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn realtime_bytes_do_not_break_a_message() {
        let v = parse(&[0x90, 0xf8, 60, 0xfe, 100]);
        assert_eq!(v, [Message::new(0x90, 60, 100)]);
    }

    #[test]
    fn sysex_and_system_common_are_skipped_and_cancel_running_status() {
        assert!(parse(&[0xf0, 1, 2, 3, 0xf7]).is_empty());
        let v = parse(&[0x90, 60, 100, 0xf0, 9, 9, 0xf7, 62, 90]);
        assert_eq!(
            v,
            [Message::new(0x90, 60, 100)],
            "data after SysEx has no status"
        );
        assert!(parse(&[0xf2, 1, 2]).is_empty());
    }

    #[test]
    fn program_and_pressure_take_one_data_byte() {
        assert_eq!(
            parse(&[0xc2, 5, 0xd0, 7]),
            [Message::new(0xc2, 5, 0), Message::new(0xd0, 7, 0)]
        );
    }

    #[test]
    fn stray_data_without_status_is_dropped() {
        assert!(parse(&[1, 2, 3]).is_empty());
    }
}
