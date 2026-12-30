//! What the Audio and MIDI pages show: plain data the host fills from the real device layer. This module knows nothing
//! about operating systems; with `available == false` the pages keep the original's "engine not available" text.

/// Audio page (`AudioSection`): driver, output device, input device, sample rate, buffer size, info text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioView {
    /// A device layer exists and was asked. False = no host (headless tests, no engine).
    pub available: bool,
    pub driver: String,
    /// The output box after its first entry (`Default Output`); a device that cannot be used now carries the reason, e.g.
    /// "  (not connected)".
    pub outputs: Vec<String>,
    /// Which of `outputs` can be chosen now (one flag each; a missing flag means yes).
    pub outputs_ok: Vec<bool>,
    /// Index into `outputs` of the chosen output; `None` = `Default Output`.
    pub output: Option<usize>,
    pub rates: Vec<u32>,
    pub rate: u32,
    pub buffers: Vec<u32>,
    pub buffer: u32,
    /// Running state, errors and the buffer length, in words.
    pub info: String,
    /// The input box after its first entry (`No Input`), like `outputs`.
    pub inputs_found: Vec<String>,
    pub inputs_ok: Vec<bool>,
    /// Index into `inputs_found` of the chosen input; `None` = `No Input`.
    pub input: Option<usize>,
    /// The input the system uses by default, else the first one that can be used.
    pub input_default: Option<usize>,
    /// The input that is open now (monitoring or recording): its name and the interface it goes through.
    pub input_open: Option<(String, String)>,
    /// Why the inputs could not be listed.
    pub input_error: Option<String>,
    /// Samples recorded takes are moved earlier (+) / later (-) (`getRecordingOffset`).
    pub rec_offset: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MidiInputRow {
    /// The device name, plus "  (not connected)" when it is absent.
    pub label: String,
    pub enabled: bool,
    /// Absent devices cannot be switched on.
    pub selectable: bool,
}

/// MIDI page (`MidiSection`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MidiView {
    pub available: bool,
    pub inputs: Vec<MidiInputRow>,
    pub outputs: Vec<String>,
    /// The error text of the system's MIDI service, if it could not be asked.
    pub error: Option<String>,
    /// Inputs that could not be opened, as "name: reason" (shown under the lists; the row only says "cannot be opened").
    pub problems: Vec<String>,
    /// True while a live audio stream exists to play the notes (the original: the engine is available).
    pub playing: bool,
    /// Only this channel (1..16) reaches the instrument and the recording; 0 = every channel.
    pub channel: u8,
    /// MIDI clock and start / stop go to the outputs while the transport plays.
    pub send_clock: bool,
    /// Messages that pass the channel test are also forwarded to the outputs.
    pub thru: bool,
}

/// The first entries of the two boxes. Neither is a device.
pub const DEFAULT_OUTPUT: &str = "Default Output";
pub const NO_INPUT: &str = "No Input";

/// (text, can be chosen) of every line of a box.
fn box_lines(first: &str, rest: &[String], ok: &[bool]) -> Vec<(String, bool)> {
    std::iter::once((first.to_string(), true))
        .chain(
            rest.iter()
                .enumerate()
                .map(|(i, n)| (n.clone(), ok.get(i).copied().unwrap_or(true))),
        )
        .collect()
}

impl AudioView {
    /// Every line of the Audio Output Device box.
    pub fn output_lines(&self) -> Vec<(String, bool)> {
        box_lines(DEFAULT_OUTPUT, &self.outputs, &self.outputs_ok)
    }
    /// Every line of the Audio Input Device box.
    pub fn input_lines(&self) -> Vec<(String, bool)> {
        box_lines(NO_INPUT, &self.inputs_found, &self.inputs_ok)
    }
    pub fn rate_names(&self) -> Vec<String> {
        self.rates.iter().map(|r| format!("{r} Hz")).collect()
    }
    pub fn buffer_names(&self) -> Vec<String> {
        self.buffers
            .iter()
            .map(|b| format!("{b} samples"))
            .collect()
    }
    pub fn output_name(&self) -> String {
        self.output
            .and_then(|i| self.outputs.get(i).cloned())
            .unwrap_or_else(|| DEFAULT_OUTPUT.into())
    }
    pub fn rate_name(&self) -> String {
        if self.rate == 0 {
            "(default)".into()
        } else {
            format!("{} Hz", self.rate)
        }
    }
    pub fn buffer_name(&self) -> String {
        if self.buffer == 0 {
            "(default)".into()
        } else {
            format!("{} samples", self.buffer)
        }
    }
    /// Text of the Audio Input Device box.
    pub fn input_name(&self) -> String {
        self.input
            .and_then(|i| self.inputs_found.get(i).cloned())
            .unwrap_or_else(|| NO_INPUT.into())
    }
    pub fn inputs_text(&self) -> String {
        const NOTE: &str = "The chosen input is saved and used when an armed audio track records.";
        let active = match self.input {
            None => "Active input: No Input (playback is not affected).".to_string(),
            Some(i) if self.inputs_ok.get(i) == Some(&false) => format!(
                "The chosen input cannot be used now: {}. Playback is not affected.",
                self.input_name()
            ),
            Some(_) => match &self.input_open {
                Some((name, driver)) if driver.is_empty() => format!("Active input: {name}."),
                Some((name, driver)) => format!("Active input: {name} (driver: {driver})."),
                None => format!(
                    "Chosen input: {}. It is opened when a track is monitored or recorded.",
                    self.input_name()
                ),
            },
        };
        if let Some(e) = &self.input_error {
            return format!("{active}\nThe audio inputs cannot be listed: {e}");
        }
        let found: Vec<String> = self
            .input_lines()
            .into_iter()
            .skip(1)
            .filter(|l| l.1)
            .map(|l| l.0)
            .collect();
        if found.is_empty() {
            format!("{active}\nNo audio input device was found. {NOTE}")
        } else {
            format!("{active}\nAudio inputs found: {}. {NOTE}", found.join(", "))
        }
    }
}

impl MidiView {
    /// The explanation under the lists (`MidiSection::refreshInfo`).
    /// Text of the channel box.
    pub fn channel_name(&self) -> String {
        match self.channel {
            0 => "All channels".into(),
            n => format!("Channel {n}"),
        }
    }

    /// Names of the channel menu (index 0 = all).
    pub fn channel_names() -> Vec<String> {
        std::iter::once("All channels".to_string())
            .chain((1..=16).map(|n| format!("Channel {n}")))
            .collect()
    }

    pub fn info(&self) -> String {
        if let Some(e) = &self.error {
            return format!("MIDI devices cannot be listed: {e}");
        }
        if !self.available {
            return "The audio engine is not available, so MIDI devices cannot be used.".into();
        }
        let mut s = if self.inputs.is_empty() {
            "No MIDI input device was found. Connect a MIDI keyboard or controller; it appears here by itself.".to_string()
        } else {
            "Arm a MIDI track (R) to play it from the enabled inputs. Notes play through the track's instrument (the built-in one or a hosted plug-in); each MIDI track has its own input, channel and output menus, and an armed track records what you play.".to_string()
        };
        if !self.playing {
            s.push_str("\nNo audio stream is running, so the notes cannot sound yet.");
        }
        if self.outputs.is_empty() {
            s.push_str("\nNo MIDI output device was found.");
        } else {
            s.push_str("\nOutputs play the notes of tracks routed to them, and receive MIDI clock and thru when those are switched on above.");
        }
        for p in &self.problems {
            s.push_str(&format!("\n{p}"));
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_show_units() {
        let v = AudioView {
            rates: vec![44100, 48000],
            buffers: vec![256],
            rate: 48000,
            buffer: 0,
            ..Default::default()
        };
        assert_eq!(v.rate_names(), ["44100 Hz", "48000 Hz"]);
        assert_eq!(v.buffer_names(), ["256 samples"]);
        assert_eq!(v.rate_name(), "48000 Hz");
        assert_eq!(v.buffer_name(), "(default)");
        assert_eq!(v.output_name(), "Default Output");
        assert_eq!(v.output_lines(), [("Default Output".to_string(), true)]);
        assert_eq!(v.input_name(), "No Input");
        assert_eq!(v.input_lines(), [("No Input".to_string(), true)]);
        let v = AudioView {
            outputs: vec!["A".into()],
            ..Default::default()
        };
        assert_eq!(v.output_name(), "Default Output", "nothing chosen");
        let v = AudioView {
            outputs: vec!["A".into(), "B  (not connected)".into()],
            outputs_ok: vec![true, false],
            output: Some(1),
            ..Default::default()
        };
        assert_eq!(v.output_name(), "B  (not connected)");
        let lines = v.output_lines();
        assert_eq!(lines.len(), 3);
        assert!(lines[1].1 && !lines[2].1);
    }

    #[test]
    fn the_input_text_says_what_is_open_and_through_what() {
        let mut v = AudioView {
            inputs_found: vec!["Mic A".into(), "Mic B".into()],
            input: Some(1),
            ..Default::default()
        };
        assert!(v
            .inputs_text()
            .starts_with("Chosen input: Mic B. It is opened when"));
        v.input_open = Some(("Mic B".into(), "winmm".into()));
        assert!(v
            .inputs_text()
            .starts_with("Active input: Mic B (driver: winmm)."));
        v.input_error = Some("no service".into());
        assert!(v.inputs_text().contains("cannot be listed: no service"));
        v.input = None;
        assert!(v.inputs_text().starts_with("Active input: No Input"));
    }

    #[test]
    fn midi_info_follows_the_state() {
        let mut v = MidiView {
            available: true,
            ..Default::default()
        };
        assert!(v.info().starts_with("No MIDI input device was found."));
        assert!(v.info().contains("No MIDI output device was found."));
        v.inputs.push(MidiInputRow {
            label: "Keys".into(),
            enabled: true,
            selectable: true,
        });
        v.playing = true;
        assert!(v.info().starts_with("Arm a MIDI track (R)"));
        assert!(!v.info().contains("No audio stream"));
        v.error = Some("service down".into());
        assert_eq!(v.info(), "MIDI devices cannot be listed: service down");
    }
}
