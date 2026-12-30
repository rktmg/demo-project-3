//! Mixer Inserts as the Studio state shows them (the original's `InsertStrip` / `MixerView::layoutInserts`).
//!
//! An Insert is a number. The strips are sparse and unlimited: strip N exists for every N up to the highest number anything uses
//! plus room to scroll. Insert N is the strip of a track when a track carries that number (`mapped`: the strip then shows and edits
//! that track's fader, pan, Mute, Solo, effects and sends); otherwise it is a stand-alone Insert whose fader, pan, Mute, Solo and
//! effect-chain bypass live in `records`. Clips and Channel Rack channels route to an Insert by number (`clip_insert`,
//! `channel_insert`). The host (`yamaar-app::project_view`) fills this from the project and writes it back; the rules (who may take
//! which number) are `yamaar_model::inserts`.

use std::collections::BTreeMap;

/// Strips the scroll area keeps beyond the last used Insert (the original's `used + 24`).
pub const ROOM_BEYOND_USED: i64 = 24;

/// The Mixer always allows at least this many strips plus the room (the original shows Inserts 1..16 in a new project).
pub const MIN_USED: i64 = 16;

/// Strips that fit left of the Master strip in a Mixer `width` px wide.
pub fn visible_count(width: f32) -> i64 {
    (((width - crate::mixer::MASTER_W - crate::mixer::MASTER_GAP) / crate::mixer::STRIP_W).floor()
        as i64)
        .max(1)
}

/// A stand-alone Insert: no track carries its number.
#[derive(Clone, Debug, PartialEq)]
pub struct InsertUi {
    pub volume: f32,
    pub pan: f32,
    pub mute: bool,
    pub solo: bool,
    /// The whole effect chain is switched off (the dry signal passes).
    pub chain_bypass: bool,
    /// The names of the effects of the Insert's channel record (shown on the strip; the chain plays from the project file).
    pub effects: Vec<String>,
    /// Number of sends of the channel record.
    pub sends: usize,
    /// Kind tags of the chain, in order ("eq", "compressor", "reverb", "delay", "tune"; built-in effects only, no hosted
    /// plug-ins on a stand-alone Insert yet). Editable from the Mixer strip (Add / Remove / Bypass); parallel to
    /// `effect_off`. `effects` (above) stays the display text; the project is written from these two.
    pub effect_tags: Vec<String>,
    /// Bypass of each effect of `effect_tags`, parallel to it.
    pub effect_off: Vec<bool>,
    /// Power of each effect (true = switched off), its parameters (0..1) and the track its side-chain listens to (-1 = none),
    /// parallel to `effect_tags`. Shown here; edited as typed project commands (`app/insert_fx.rs`).
    pub effect_disabled: Vec<bool>,
    pub effect_params: Vec<Vec<f32>>,
    pub effect_keys: Vec<i64>,
    /// Ids of the Return tracks this stand-alone Insert sends to (editable: "+ Sends" adds or removes one; level,
    /// pre/post and automation are not editable here yet, see `KNOWN_LIMITATIONS.md`).
    pub send_returns: Vec<i64>,
    /// Fader (Volume) automation, 0..1 lane values (the project's `"automation"` of the channel record), recorded
    /// while Automation Write is on and the song plays; empty = the fader is not automated.
    pub volume_auto: Vec<crate::studio::AutoPoint>,
    /// Pan automation, 0..1 lane values (the project's `"panAutomation"`), same rules as `volume_auto`.
    pub pan_auto: Vec<crate::studio::AutoPoint>,
}

impl Default for InsertUi {
    fn default() -> Self {
        InsertUi {
            volume: 1.0,
            pan: 0.0,
            mute: false,
            solo: false,
            chain_bypass: false,
            effects: Vec::new(),
            sends: 0,
            effect_tags: Vec::new(),
            effect_off: Vec::new(),
            effect_disabled: Vec::new(),
            effect_params: Vec::new(),
            effect_keys: Vec::new(),
            send_returns: Vec::new(),
            volume_auto: Vec::new(),
            pan_auto: Vec::new(),
        }
    }
}

impl InsertUi {
    /// The parameters of the effect at `slot`, with the defaults for any the record does not hold.
    pub fn params_of(&self, slot: usize) -> Vec<f32> {
        let tag = self.effect_tags.get(slot).map_or("", String::as_str);
        let mut v = crate::fxmath::default_params(tag).unwrap_or_default();
        for (d, p) in v
            .iter_mut()
            .zip(self.effect_params.get(slot).into_iter().flatten())
        {
            *d = *p;
        }
        v
    }

    pub fn push_effect(&mut self, tag: &str, params: Vec<f32>) {
        self.effect_tags.push(tag.to_string());
        self.effect_off.push(false);
        self.effect_disabled.push(false);
        self.effect_params.push(params);
        self.effect_keys.push(-1);
    }

    pub fn remove_effect(&mut self, slot: usize) {
        self.effect_tags.remove(slot);
        self.effect_off.remove(slot);
        self.effect_disabled.remove(slot);
        self.effect_params.remove(slot);
        self.effect_keys.remove(slot);
    }

    pub fn swap_effects(&mut self, a: usize, b: usize) {
        self.effect_tags.swap(a, b);
        self.effect_off.swap(a, b);
        self.effect_disabled.swap(a, b);
        self.effect_params.swap(a, b);
        self.effect_keys.swap(a, b);
    }

    /// True when nothing about the Insert differs from a new one (it needs no stored record).
    pub fn is_default(&self) -> bool {
        self.volume == 1.0
            && self.pan == 0.0
            && !self.mute
            && !self.solo
            && !self.chain_bypass
            && self.effects.is_empty()
            && self.sends == 0
            && self.effect_tags.is_empty()
            && self.send_returns.is_empty()
            && self.volume_auto.is_empty()
            && self.pan_auto.is_empty()
    }
}

/// The Mixer Insert part of the Studio state.
#[derive(Clone, Debug, PartialEq)]
pub struct InsertMixer {
    /// Stand-alone Inserts the user (or the file) changed, by number. Part of undo.
    pub records: BTreeMap<i64, InsertUi>,
    /// Clip id -> the Insert its audio is routed through (only numbers above 0). Part of undo.
    pub clip_insert: BTreeMap<i64, i64>,
    /// Track id -> Return-track id the track's output is sent to ("Output to Insert N").
    /// A track absent from this map goes to the Master (`out_insert == -1`). Part of undo.
    pub track_out_insert: BTreeMap<i64, i64>,
    /// Insert number -> id of the track whose strip it is (derived from the project; not undone by itself).
    pub mapped: BTreeMap<i64, i64>,
    /// Insert number -> ids of the audio / MIDI tracks that play into it (a clip routed there or an output routed there); the
    /// strip's R arms them (derived from the project).
    pub feeders: BTreeMap<i64, Vec<i64>>,
    /// The hosted plug-ins of each stand-alone Insert (derived from the project; the application adds what the running plug-in says).
    pub hosted: BTreeMap<i64, Vec<crate::studio::HostedView>>,
    /// The first track id the engine uses for stand-alone Insert strips (derived from the project; `0` = none). Insert
    /// N's meter is `track_meters[virtual_base + N]`.
    pub virtual_base: i64,
    /// The highest number anything uses (derived from the project).
    pub used: i64,
    /// Number of the first strip in view (view state: not saved, not undone).
    pub first: i64,
    /// The selected Insert, 0 = none (view state).
    pub selected: i64,
    /// A number being typed into an Insert selector (view state).
    pub edit: Option<crate::insert_selector::TextEdit>,
}

impl Default for InsertMixer {
    fn default() -> Self {
        InsertMixer {
            records: BTreeMap::new(),
            clip_insert: BTreeMap::new(),
            track_out_insert: BTreeMap::new(),
            mapped: BTreeMap::new(),
            feeders: BTreeMap::new(),
            hosted: BTreeMap::new(),
            virtual_base: 0,
            used: 0,
            first: 1,
            selected: 0,
            edit: None,
        }
    }
}

impl InsertMixer {
    /// The hosted plug-in with effect id `effect` on stand-alone Insert `n`.
    pub fn plugin(&self, n: i64, effect: i64) -> Option<&crate::studio::HostedView> {
        self.hosted.get(&n)?.iter().find(|h| h.effect_id == effect)
    }

    pub fn plugin_mut(&mut self, n: i64, effect: i64) -> Option<&mut crate::studio::HostedView> {
        let all = self.hosted.get_mut(&n)?;
        all.iter_mut().find(|h| h.effect_id == effect)
    }

    /// The hosted plug-in behind effect `tag` of Insert `n`, if it is one.
    pub fn plugin_of(&self, n: i64, tag: &str) -> Option<&crate::studio::HostedView> {
        self.plugin(n, crate::studio::hosted_id(tag)?)
    }

    /// The name shown for effect `tag` of Insert `n`.
    pub fn effect_name(&self, n: i64, tag: &str) -> String {
        match (self.plugin_of(n, tag), crate::studio::hosted_id(tag)) {
            (Some(h), _) => h.name.clone(),
            (None, Some(_)) => "Plug-in".into(),
            (None, None) => crate::studio::insert_name(tag).into(),
        }
    }

    /// How many strips the scroll area holds: room beyond the last used Insert and beyond the last one in view.
    pub fn extent(&self, visible: i64) -> i64 {
        (self.used.max(MIN_USED) + ROOM_BEYOND_USED)
            .max(self.first + visible + ROOM_BEYOND_USED)
            .clamp(1, yamaar_model::inserts::MAX_INSERT)
    }

    /// Highest first strip: the scroll area ends `extent` strips from the start.
    pub fn max_first(&self, visible: i64) -> i64 {
        (self.extent(visible) - visible + 1).max(1)
    }

    /// Scrolls to put strip `first` at the left edge.
    pub fn scroll_to(&mut self, first: i64, visible: i64) {
        self.first = first.clamp(1, self.max_first(visible));
    }

    /// Makes Insert `n` visible.
    pub fn reveal(&mut self, n: i64, visible: i64) {
        if n < self.first {
            self.scroll_to(n, visible);
        } else if n >= self.first + visible {
            self.scroll_to(n - visible + 1, visible);
        }
    }

    /// The scroll thumb in a track `track_w` px wide: (x, width). The thumb is as wide as the part of the row in view.
    pub fn thumb(&self, track_w: f32, visible: i64) -> (f32, f32) {
        let extent = self.extent(visible) as f32;
        let w = (track_w * visible as f32 / extent).clamp(24.0_f32.min(track_w), track_w);
        let span = (track_w - w).max(0.0);
        let steps = (self.max_first(visible) - 1).max(1) as f32;
        (span * (self.first - 1) as f32 / steps, w)
    }

    /// The first strip for a thumb whose left edge is at `x` in a track `track_w` px wide (the inverse of [`Self::thumb`]).
    pub fn first_for_thumb(&self, x: f32, track_w: f32, visible: i64) -> i64 {
        let (_, w) = self.thumb(track_w, visible);
        let span = (track_w - w).max(1.0);
        let steps = (self.max_first(visible) - 1).max(1) as f32;
        1 + (x.clamp(0.0, span) / span * steps).round() as i64
    }

    /// The settings of stand-alone Insert `n` (the defaults when it has no record).
    pub fn record(&self, n: i64) -> InsertUi {
        self.records.get(&n).cloned().unwrap_or_default()
    }

    /// Edits stand-alone Insert `n`; a record that goes back to the defaults is dropped (the map stays sparse).
    pub fn edit(&mut self, n: i64, f: impl FnOnce(&mut InsertUi)) {
        let mut r = self.record(n);
        f(&mut r);
        if r.is_default() {
            self.records.remove(&n);
        } else {
            self.records.insert(n, r);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strip_row_is_sparse_and_always_has_room_to_scroll() {
        let mut m = InsertMixer::default();
        assert_eq!(m.extent(10), MIN_USED + ROOM_BEYOND_USED);
        m.used = 40;
        assert_eq!(m.extent(10), 40 + ROOM_BEYOND_USED);
        m.scroll_to(1_000_000, 10);
        assert!(
            m.first > 40,
            "scrolling to the right never ends at the last used Insert"
        );
        m.scroll_to(-5, 10);
        assert_eq!(m.first, 1);
    }

    #[test]
    fn a_record_that_goes_back_to_the_defaults_is_dropped() {
        let mut m = InsertMixer::default();
        m.edit(7, |r| r.volume = 0.5);
        assert_eq!(m.records.len(), 1);
        m.edit(7, |r| r.volume = 1.0);
        assert!(m.records.is_empty());
    }

    #[test]
    fn the_thumb_follows_the_view_and_maps_back() {
        let mut m = InsertMixer::default();
        let (x0, w) = m.thumb(1000.0, 12);
        assert_eq!(x0, 0.0);
        assert!(w > 24.0 && w < 1000.0);
        m.scroll_to(m.max_first(12), 12);
        let (x1, w1) = m.thumb(1000.0, 12);
        // the row has no end (room is kept beyond the view), so the thumb moves right but stays inside its track
        assert!(x1 > x0 && x1 + w1 <= 1000.5, "{x1} {w1}");
        let back = m.first_for_thumb(x1, 1000.0, 12);
        assert!((back - m.first).abs() <= 1, "{back} vs {}", m.first);
        assert_eq!(m.first_for_thumb(0.0, 1000.0, 12), 1);
    }

    #[test]
    fn reveal_scrolls_the_minimum() {
        let mut m = InsertMixer::default();
        m.reveal(30, 10);
        assert_eq!(m.first, 21);
        m.reveal(5, 10);
        assert_eq!(m.first, 5);
        m.reveal(8, 10);
        assert_eq!(m.first, 5);
    }
}
