//! Which live MIDI input an armed MIDI track listens to (`MockTrack::midiInput / midiInputChannel`, applied in
//! `EngineCore` where the device queue is read: `strip.liveInput == -2` or another device skips the strip, and
//! `liveInputChannel != 0` lets only that channel through).

/// The input device a track listens to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// "all": every enabled input.
    All,
    /// "none", or an id that is not in the list (the original's `inputIndexOf` gives -2 for both).
    Nobody,
    /// A device, by its position in the input list.
    Device(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputFilter {
    pub source: Source,
    /// 0 = every channel, else 1..16.
    pub channel: u8,
}

impl Default for InputFilter {
    /// What listens when no MIDI track is armed: everything (a recording tap hears all, as before).
    fn default() -> Self {
        InputFilter {
            source: Source::All,
            channel: 0,
        }
    }
}

impl InputFilter {
    /// The filter of a track: `input` is the saved text ("all", "none" or a port id), `inputs` the ids of the open list in
    /// order.
    pub fn of_track<'a>(
        input: &str,
        channel: i64,
        mut inputs: impl Iterator<Item = &'a str>,
    ) -> InputFilter {
        let source = match input {
            "" | "all" => Source::All,
            "none" => Source::Nobody,
            id => match inputs.position(|i| i == id) {
                Some(n) => Source::Device(n),
                None => Source::Nobody,
            },
        };
        InputFilter {
            source,
            channel: channel.clamp(0, 16) as u8,
        }
    }

    /// True when a message from `device` (`None` = a release that names no input) with this status byte may pass.
    /// A release passes the device test as long as the track listens to someone, so that no note stays held.
    pub fn passes(&self, device: Option<usize>, status: u8) -> bool {
        let from_ok = match (self.source, device) {
            (Source::Nobody, _) => false,
            (Source::Device(want), Some(got)) => want == got,
            _ => true,
        };
        from_ok && (self.channel == 0 || self.channel == (status & 0x0f) + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDS: [&str; 3] = ["a", "b", "c"];

    fn f(input: &str, ch: i64) -> InputFilter {
        InputFilter::of_track(input, ch, IDS.iter().copied())
    }

    #[test]
    fn the_saved_text_is_read_like_the_original() {
        assert_eq!(f("all", 0).source, Source::All);
        assert_eq!(f("", 0).source, Source::All);
        assert_eq!(f("none", 0).source, Source::Nobody);
        assert_eq!(f("b", 0).source, Source::Device(1));
        assert_eq!(f("gone", 0).source, Source::Nobody);
        assert_eq!(f("all", 99).channel, 16);
        assert_eq!(f("all", -3).channel, 0);
    }

    #[test]
    fn device_and_channel_decide() {
        let all = f("all", 0);
        assert!(all.passes(Some(2), 0x90) && all.passes(None, 0x85));
        let b = f("b", 0);
        assert!(b.passes(Some(1), 0x90) && !b.passes(Some(0), 0x90));
        assert!(b.passes(None, 0x80), "a release is let through");
        let ch3 = f("all", 3);
        assert!(ch3.passes(Some(0), 0x92) && !ch3.passes(Some(0), 0x90));
        assert!(!f("none", 0).passes(Some(0), 0x90) && !f("none", 0).passes(None, 0x80));
    }
}
