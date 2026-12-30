//! Channel Rack data (original `MockProject::rack`: channels, patterns, step rows) and its pure edit operations.
//! No drawing and no I/O: `beatstation.rs` paints it, `app/rack_ui.rs` edits it, `yamaar-app` reads / writes the project.

pub const MAX_STEPS: usize = 64;
pub const DEFAULT_VELOCITY: i32 = 100;
pub const STEP_CHOICES: [usize; 3] = [16, 32, 64];
/// The creation cap of the model (`yamaar_model::rack::MAX_CHANNELS`); one value for both.
pub const MAX_CHANNELS: usize = yamaar_model::rack::MAX_CHANNELS;
pub const MAX_PATTERNS: usize = 64;

/// Sound sources a channel can have (`RackChannelRec::source`).
pub const DRUM_SOURCES: [(&str, &str, u32); 5] = [
    ("kick", "Kick", 0xffff8a3d),
    ("snare", "Snare", 0xff3ecf8e),
    ("clap", "Clap", 0xffc678dd),
    ("closedhat", "Closed Hat", 0xffe9b949),
    ("openhat", "Open Hat", 0xff26c6da),
];

#[derive(Clone, Debug, PartialEq)]
pub struct RackChannel {
    pub id: i64,
    pub name: String,
    pub source: String,
    pub colour: u32,
    /// Linear 0..1.25 and -1..1 as stored.
    pub volume: f32,
    pub pan: f32,
    pub mute: bool,
    pub solo: bool,
    /// Project track the channel plays into (-1 = Master).
    pub route_track: i64,
    /// The Mixer Insert the channel plays into (0 = none; the channel then follows `route_track`).
    pub insert: i64,
}

/// One step of a row: `(index, velocity 1..127, on)`. An off step is kept only when its velocity is not the default.
pub type Step = (usize, i32, bool);

#[derive(Clone, Debug, PartialEq)]
pub struct RackRow {
    pub channel: i64,
    pub steps: Vec<Step>,
}

/// The MIDI notes one channel plays in one pattern (the original's version-16 `noteClips`, the pattern MIDI Editor). A channel
/// with notes plays them instead of its steps. Beats are measured from the start of the pattern.
#[derive(Clone, Debug, PartialEq)]
pub struct RackNoteSet {
    pub channel: i64,
    pub notes: Vec<crate::arrangement::MidiNote>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RackPattern {
    pub id: i64,
    pub name: String,
    pub steps: usize,
    pub colour: u32,
    pub rows: Vec<RackRow>,
    /// One set per channel that has notes (none by default).
    pub note_sets: Vec<RackNoteSet>,
}

/// Length of a pattern in beats: 16 steps are one bar of 4 beats (a step is a sixteenth note).
pub fn pattern_length_beats(steps: usize) -> f64 {
    steps as f64 * 0.25
}

impl RackPattern {
    /// The note set of `channel`, if it has one.
    pub fn notes_of(&self, channel: i64) -> Option<&RackNoteSet> {
        self.note_sets.iter().find(|s| s.channel == channel)
    }

    /// The note list of `channel`, created empty when the channel has no set yet (the MIDI Editor edits it in place).
    pub fn notes_mut(&mut self, channel: i64) -> &mut Vec<crate::arrangement::MidiNote> {
        if let Some(i) = self.note_sets.iter().position(|s| s.channel == channel) {
            return &mut self.note_sets[i].notes;
        }
        self.note_sets.push(RackNoteSet {
            channel,
            notes: Vec::new(),
        });
        let last = self.note_sets.len() - 1;
        &mut self.note_sets[last].notes
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct RackState {
    pub channels: Vec<RackChannel>,
    pub patterns: Vec<RackPattern>,
    pub selected_pattern: i64,
    pub selected_channel: i64,
    pub selected_step: Option<usize>,
}

const PATTERN_COLOURS: [u32; 6] = [
    0xff4aa8ff, 0xffff8a3d, 0xff3ecf8e, 0xffc678dd, 0xffe9b949, 0xfff06292,
];

impl RackState {
    pub fn is_empty(&self) -> bool {
        self.channels.is_empty() && self.patterns.is_empty()
    }

    pub fn pattern_index(&self) -> Option<usize> {
        self.patterns
            .iter()
            .position(|p| p.id == self.selected_pattern)
    }

    pub fn pattern(&self) -> Option<&RackPattern> {
        self.pattern_index().map(|i| &self.patterns[i])
    }

    pub fn channel_row(&self) -> Option<usize> {
        self.channels
            .iter()
            .position(|c| c.id == self.selected_channel)
    }

    fn next_channel_id(&self) -> i64 {
        self.channels.iter().map(|c| c.id).max().unwrap_or(0) + 1
    }

    fn next_pattern_id(&self) -> i64 {
        self.patterns.iter().map(|p| p.id).max().unwrap_or(0) + 1
    }

    /// `(on, velocity)` of a step of the selected pattern.
    pub fn step(&self, channel: i64, k: usize) -> (bool, i32) {
        self.pattern()
            .and_then(|p| p.rows.iter().find(|r| r.channel == channel))
            .and_then(|r| r.steps.iter().find(|s| s.0 == k))
            .map_or((false, DEFAULT_VELOCITY), |s| (s.2, s.1))
    }

    /// Sets a step of the selected pattern. Returns true when something changed.
    pub fn set_step(&mut self, channel: i64, k: usize, on: bool, velocity: Option<i32>) -> bool {
        let Some(pi) = self.pattern_index() else {
            return false;
        };
        if k >= self.patterns[pi].steps || !self.channels.iter().any(|c| c.id == channel) {
            return false;
        }
        let (was_on, was_vel) = self.step(channel, k);
        let vel = velocity.map_or(was_vel, |v| v.clamp(1, 127));
        if was_on == on && was_vel == vel {
            return false;
        }
        let p = &mut self.patterns[pi];
        let ri = match p.rows.iter().position(|r| r.channel == channel) {
            Some(i) => i,
            None => {
                p.rows.push(RackRow {
                    channel,
                    steps: Vec::new(),
                });
                p.rows.len() - 1
            }
        };
        let row = &mut p.rows[ri];
        row.steps.retain(|s| s.0 != k);
        if on || vel != DEFAULT_VELOCITY {
            row.steps.push((k, vel, on));
            row.steps.sort_by_key(|s| s.0);
        }
        true
    }

    /// Velocity of a step (keeps its on / off state). Returns true when it changed.
    pub fn set_step_velocity(&mut self, channel: i64, k: usize, velocity: i32) -> bool {
        let on = self.step(channel, k).0;
        self.set_step(channel, k, on, Some(velocity))
    }

    pub fn toggle_step(&mut self, channel: i64, k: usize) -> bool {
        let on = self.step(channel, k).0;
        self.set_step(channel, k, !on, None)
    }

    pub fn add_pattern(&mut self) -> i64 {
        if self.patterns.len() >= MAX_PATTERNS {
            return self.selected_pattern;
        }
        let id = self.next_pattern_id();
        let colour = PATTERN_COLOURS[(id as usize - 1) % PATTERN_COLOURS.len()];
        self.patterns.push(RackPattern {
            id,
            name: format!("Pattern {id}"),
            steps: 16,
            colour,
            rows: Vec::new(),
            note_sets: Vec::new(),
        });
        self.selected_pattern = id;
        id
    }

    pub fn duplicate_pattern(&mut self) -> Option<i64> {
        let src = self.pattern()?.clone();
        if self.patterns.len() >= MAX_PATTERNS {
            return None;
        }
        let id = self.next_pattern_id();
        self.patterns.push(RackPattern {
            id,
            name: format!("{} copy", src.name),
            ..src
        });
        self.selected_pattern = id;
        Some(id)
    }

    /// Clones pattern `id` into a new pattern named "<name> (unique)" (Make Unique). The selection does not move. `None` at the
    /// pattern cap or when `id` does not exist.
    pub fn clone_pattern_unique(&mut self, id: i64) -> Option<i64> {
        let src = self.patterns.iter().find(|p| p.id == id)?.clone();
        if self.patterns.len() >= MAX_PATTERNS {
            return None;
        }
        let new = self.next_pattern_id();
        self.patterns.push(RackPattern {
            id: new,
            name: format!("{} (unique)", src.name),
            ..src
        });
        Some(new)
    }

    /// Deletes the selected pattern (the last one cannot be deleted); the neighbour becomes the selection.
    pub fn delete_pattern(&mut self) -> bool {
        let Some(i) = self.pattern_index() else {
            return false;
        };
        if self.patterns.len() <= 1 {
            return false;
        }
        self.patterns.remove(i);
        self.selected_pattern = self.patterns[i.min(self.patterns.len() - 1)].id;
        self.selected_step = None;
        true
    }

    /// Moves pattern `id` one place earlier (`delta < 0`) or later (`delta > 0`) in the list; false at either end.
    pub fn move_pattern(&mut self, id: i64, delta: i32) -> bool {
        let Some(i) = self.patterns.iter().position(|p| p.id == id) else {
            return false;
        };
        let j = i as i64 + i64::from(delta.signum());
        if j < 0 || j >= self.patterns.len() as i64 {
            return false;
        }
        self.patterns.swap(i, j as usize);
        true
    }

    pub fn rename_pattern(&mut self, name: &str) -> bool {
        let name = name.trim();
        match self.pattern_index() {
            Some(i) if !name.is_empty() && self.patterns[i].name != name => {
                self.patterns[i].name = name.to_string();
                true
            }
            _ => false,
        }
    }

    /// Steps of the selected pattern (16 / 32 / 64). Steps past the new length are dropped.
    pub fn set_pattern_steps(&mut self, steps: usize) -> bool {
        let Some(i) = self.pattern_index() else {
            return false;
        };
        if !STEP_CHOICES.contains(&steps) || self.patterns[i].steps == steps {
            return false;
        }
        let p = &mut self.patterns[i];
        p.steps = steps;
        for r in &mut p.rows {
            r.steps.retain(|s| s.0 < steps);
        }
        self.selected_step = self.selected_step.filter(|s| *s < steps);
        true
    }

    pub fn select_pattern_by_offset(&mut self, delta: isize) -> bool {
        let Some(i) = self.pattern_index() else {
            return false;
        };
        let n = (i as isize + delta).clamp(0, self.patterns.len() as isize - 1) as usize;
        let id = self.patterns[n].id;
        let changed = id != self.selected_pattern;
        self.selected_pattern = id;
        changed
    }

    /// Adds a built-in drum channel (`source` from `DRUM_SOURCES`) or the "synth".
    pub fn add_channel(&mut self, source: &str) -> Option<i64> {
        if self.channels.len() >= MAX_CHANNELS {
            return None;
        }
        let (name, colour) = DRUM_SOURCES
            .iter()
            .find(|d| d.0 == source)
            .map(|d| (d.1.to_string(), d.2))
            .unwrap_or_else(|| ("Synth".to_string(), 0xff9ccc65));
        let id = self.next_channel_id();
        self.channels.push(RackChannel {
            id,
            name,
            source: source.into(),
            colour,
            volume: 1.0,
            pan: 0.0,
            mute: false,
            solo: false,
            route_track: -1,
            insert: 0,
        });
        if self.selected_channel < 0 || self.channel_row().is_none() {
            self.selected_channel = id;
        }
        Some(id)
    }

    pub fn delete_channel(&mut self, id: i64) -> bool {
        let Some(i) = self.channels.iter().position(|c| c.id == id) else {
            return false;
        };
        self.channels.remove(i);
        for p in &mut self.patterns {
            p.rows.retain(|r| r.channel != id);
        }
        if self.selected_channel == id {
            self.selected_channel = self
                .channels
                .get(i.min(self.channels.len().saturating_sub(1)))
                .map_or(-1, |c| c.id);
        }
        true
    }

    /// Mute / solo as the engine sees them: a channel sounds when it is not muted and, if any channel is soloed, is soloed.
    pub fn audible(&self, id: i64) -> bool {
        let any_solo = self.channels.iter().any(|c| c.solo);
        self.channels
            .iter()
            .find(|c| c.id == id)
            .is_some_and(|c| !c.mute && (!any_solo || c.solo))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rack() -> RackState {
        let mut r = RackState {
            selected_channel: -1,
            ..Default::default()
        };
        r.add_channel("kick");
        r.add_channel("snare");
        r.add_pattern();
        r
    }

    #[test]
    fn steps_toggle_and_store_sparsely() {
        let mut r = rack();
        assert!(r.toggle_step(1, 4));
        assert_eq!(r.step(1, 4), (true, 100));
        assert!(r.set_step(1, 4, true, Some(60)));
        assert_eq!(r.step(1, 4), (true, 60));
        assert!(r.toggle_step(1, 4));
        assert_eq!(
            r.step(1, 4),
            (false, 60),
            "an off step keeps a non-default velocity"
        );
        assert!(r.set_step(1, 4, false, Some(100)));
        assert!(r.pattern().unwrap().rows[0].steps.is_empty());
        assert!(!r.set_step(1, 99, true, None), "outside the pattern");
        assert!(!r.set_step(9, 0, true, None), "unknown channel");
    }

    #[test]
    fn pattern_operations() {
        let mut r = rack();
        r.toggle_step(1, 0);
        r.set_pattern_steps(32);
        r.toggle_step(1, 20);
        let dup = r.duplicate_pattern().unwrap();
        assert_eq!(r.pattern().unwrap().id, dup);
        assert_eq!(r.step(1, 20), (true, 100));
        r.set_pattern_steps(16);
        assert_eq!(
            r.step(1, 20),
            (false, 100),
            "steps past the new length are dropped"
        );
        assert!(r.delete_pattern());
        assert!(!r.delete_pattern(), "the last pattern stays");
        assert!(r.rename_pattern("Verse"));
        assert_eq!(r.pattern().unwrap().name, "Verse");
    }

    #[test]
    fn channels_and_solo() {
        let mut r = rack();
        r.toggle_step(2, 3);
        assert!(r.audible(1) && r.audible(2));
        r.channels[1].solo = true;
        assert!(!r.audible(1) && r.audible(2));
        r.channels[1].mute = true;
        assert!(!r.audible(2));
        assert!(r.delete_channel(2));
        assert!(r.pattern().unwrap().rows.iter().all(|row| row.channel != 2));
        assert_eq!(r.selected_channel, 1);
    }
}
