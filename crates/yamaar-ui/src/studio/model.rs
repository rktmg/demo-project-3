//! Track, automation, routing, plugin-slot and meter data of the Studio (`StudioTrack`, `TrackView`, `HostedView`, `MeterState`).

use super::*;

/// Insert slots of one channel: the project limit of the original (`maxEffectsPerTrack`). The mixer strip shows three rows of
/// the chain at a time and scrolls; the Device and Plugins tabs scroll their lists.
/// Which Device-tab rows are expanded, kept as a growable list: a track's chain has no fixed length, so a row past the end
/// of the list is simply "not expanded".
pub trait ExpandedRows {
    fn expanded(&self, slot: usize) -> bool;
    fn set_expanded(&mut self, slot: usize, on: bool);
    /// A row was removed: the rows below move up.
    fn remove_row(&mut self, slot: usize);
    fn swap_rows(&mut self, a: usize, b: usize);
    /// A row was inserted at the front (collapsed).
    fn insert_front(&mut self);
}

impl ExpandedRows for Vec<bool> {
    fn expanded(&self, slot: usize) -> bool {
        self.get(slot).copied().unwrap_or(false)
    }
    fn set_expanded(&mut self, slot: usize, on: bool) {
        if slot >= self.len() {
            if !on {
                return;
            }
            self.resize(slot + 1, false);
        }
        self[slot] = on;
    }
    fn remove_row(&mut self, slot: usize) {
        if slot < self.len() {
            self.remove(slot);
        }
    }
    fn swap_rows(&mut self, a: usize, b: usize) {
        let m = a.max(b);
        if m >= self.len() {
            self.resize(m + 1, false);
        }
        self.swap(a, b);
    }
    fn insert_front(&mut self) {
        self.insert(0, false);
    }
}

#[derive(Clone)]
pub struct StudioTrack {
    /// Project track id (0 = not bound to a project track yet; the demo's tracks are all 0).
    pub id: i64,
    /// Track this one was duplicated from (0 = none), for the host to clone its model data.
    pub origin: i64,
    pub header: TrackHeaderState,
    /// Minimize / collapse / automation lane state (view data).
    pub lane: TrackView,
    pub kind: RowKind,
    pub parent: Option<usize>,
    pub height: f32,
    /// A hidden processing track of older projects: Studio's track list does not show it (the original's `studioHidden`).
    pub studio_hidden: bool,
}

/// Parameter an automation lane shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AutoParam {
    Volume,
    Pan,
    /// The level of the send with this id (`AutomationParam::Send` + `automationSendId`).
    Send(i64),
    /// Parameter `param` of insert `slot` (`AutomationParam::Effect` + plug-in id + parameter index).
    Effect {
        slot: usize,
        param: usize,
    },
}

/// One automation point: `beat` on the timeline, `value` 0..1 (volume: 0..1.25 mapped to 0..1; pan: -1..1 mapped to 0..1).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct AutoPoint {
    pub beat: f64,
    pub value: f32,
}

/// What an audio track records from (`MockTrack::inputChannel / inputStereo / monitorInput`): channel `channel`
/// (0-based), with `channel + 1` when `stereo`; `monitor` = heard through the track while it is armed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrackInput {
    pub channel: i64,
    pub stereo: bool,
    pub monitor: bool,
}

/// What a MIDI track plays and sends (`MockTrack::midiChannel / midiInput / midiInputChannel / midiOutput`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MidiRouting {
    /// 1..16: the channel of the events sent to the MIDI output.
    pub channel: i64,
    pub input: String,
    pub input_channel: i64,
    /// The output port id; empty = none.
    pub output: String,
}

impl Default for MidiRouting {
    fn default() -> Self {
        MidiRouting {
            channel: 1,
            input: "all".into(),
            input_channel: 0,
            output: String::new(),
        }
    }
}

/// A MIDI port as the track menu lists it (`IAudioEngine::MidiDeviceInfo`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MidiPort {
    pub id: String,
    pub name: String,
    pub present: bool,
}

/// A MIDI input port as the track menu lists it (`IAudioEngine::MidiDeviceInfo`, with `enabled`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MidiInPort {
    pub id: String,
    pub name: String,
    pub present: bool,
    /// Switched on in Settings; an input that is off is listed with "(switched off)".
    pub enabled: bool,
}

/// Row state of a track: `MockTrack::minimized / collapsed / showAutomation / automationParam` and its lane points.
#[derive(Clone, Debug)]
pub struct TrackView {
    pub minimized: bool,
    /// Folders only: hides the children.
    pub collapsed: bool,
    pub show_automation: bool,
    pub param: AutoParam,
    /// Where an edit goes when the shown send / effect lane no longer exists (`MockTrack::noLane`); always emptied first.
    pub no_lane: Vec<AutoPoint>,
    pub volume: Vec<AutoPoint>,
    pub pan: Vec<AutoPoint>,
    /// Automation lanes of insert parameters (recorded by Automation Write; not drawn under the track yet).
    pub effect_lanes: Vec<EffectLane>,
    /// Sends of this track to return tracks (`MockTrack::sends`).
    pub sends: Vec<SendView>,
    /// A return track (it receives sends; its strip says how many).
    pub is_return: bool,
    /// A pattern track (`MockTrack::Type::Pattern`): holds pattern clips only, no arm button, no fader / pan knobs.
    pub is_pattern: bool,
    /// A track that cannot send (a folder or a pattern track keeps the row empty).
    pub no_sends: bool,
    /// Insert effects, as kind tags ("eq", "compressor", "reverb", "delay", "tune"), in chain order.
    pub inserts: Vec<String>,
    /// Bypassed inserts, as kind tags of `inserts` positions (parallel to `inserts`; shorter = the rest are on).
    pub insert_off: Vec<bool>,
    /// Switched-off (power) inserts, parallel to `inserts` like `insert_off`.
    pub insert_disabled: Vec<bool>,
    /// Normalised parameters of each insert, parallel to `inserts` (missing = defaults).
    pub insert_params: Vec<Vec<f32>>,
    /// Compressor sidechain of each insert, parallel to `inserts`: (source track id, enabled); id < 0 = none.
    pub insert_sc: Vec<(i64, bool)>,
    /// Hosted (VST3) plug-ins among `inserts`: an insert tagged `plugin:<effect id>` is described by the entry with that id.
    pub hosted: Vec<HostedView>,
    /// Highest effect id the project already uses on this track (so a new hosted insert never reuses one).
    pub fx_id_floor: i64,
    /// Audio tracks: the input it records from.
    pub input: TrackInput,
    /// MIDI tracks: channel and output.
    pub midi: MidiRouting,
    /// Freeze: the project's `freeze` object (the rendered clip's id and the track's own clips); `None` = not frozen.
    /// It lives here so that undo and redo carry it along with the clips.
    pub frozen: Option<yamaar_core::Value>,
}

/// One send of a track (`MockSend`): to which return, how loud, and its level automation (0..1 = 0..1.25, like the fader).
#[derive(Clone, Debug, PartialEq)]
pub struct SendView {
    pub id: i64,
    pub return_id: i64,
    /// 0..1.25 (`automationVolumeMax`), 1.0 = 0 dB.
    pub level: f32,
    pub enabled: bool,
    pub muted: bool,
    pub pre: bool,
    pub automation: Vec<AutoPoint>,
}

/// The automation lane of one parameter of one insert (`MockPlugin::automation[param]`): `slot` is the insert's place in
/// `TrackView::inserts`, `param` its parameter index, values 0..1 as stored.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectLane {
    pub slot: usize,
    pub param: usize,
    pub points: Vec<AutoPoint>,
}

impl TrackView {
    /// An insert was removed: its lanes go and the later inserts move up one place.
    pub fn effect_lanes_remove(&mut self, slot: usize) {
        self.effect_lanes.retain(|l| l.slot != slot);
        for l in &mut self.effect_lanes {
            if l.slot > slot {
                l.slot -= 1;
            }
        }
    }

    /// Two inserts changed places: their lanes go with them.
    pub fn effect_lanes_swap(&mut self, a: usize, b: usize) {
        for l in &mut self.effect_lanes {
            if l.slot == a {
                l.slot = b;
            } else if l.slot == b {
                l.slot = a;
            }
        }
    }

    /// An insert is about to be put in front of slot 0: every lane (and the lane being shown) moves one slot later.
    pub fn shift_slots_up(&mut self) {
        for l in &mut self.effect_lanes {
            l.slot += 1;
        }
        if let AutoParam::Effect { slot, param } = self.param {
            self.param = AutoParam::Effect {
                slot: slot + 1,
                param,
            };
        }
    }

    /// The hosted plug-in of insert `slot`, if it is one.
    pub fn hosted_slot(&self, slot: usize) -> Option<&HostedView> {
        self.hosted_at(slot)
    }

    /// Slot of the hosted insert with this effect id.
    pub fn slot_of_hosted(&self, effect_id: i64) -> Option<usize> {
        self.inserts
            .iter()
            .position(|t| hosted_id(t) == Some(effect_id))
    }

    /// Name of parameter `param` of insert `slot`: a built-in effect's parameter name, or - for a hosted plug-in, where
    /// `param` is the plug-in's parameter *id* - the name the plug-in reported (or "parameter <id>" before it was read).
    pub fn effect_param_name(&self, slot: usize, param: usize) -> String {
        match (self.inserts.get(slot), self.hosted_at(slot)) {
            (_, Some(h)) => h
                .params
                .iter()
                .find(|p| p.id as usize == param)
                .map_or_else(|| format!("parameter {param}"), |p| p.name.clone()),
            (Some(tag), None) => crate::fxeditor::param_name(tag, param).to_string(),
            _ => String::new(),
        }
    }

    /// The lane of `param` of insert `slot` (made on demand).
    pub fn effect_lane_mut(&mut self, slot: usize, param: usize) -> &mut Vec<AutoPoint> {
        let k = match self
            .effect_lanes
            .iter()
            .position(|l| l.slot == slot && l.param == param)
        {
            Some(k) => k,
            None => {
                self.effect_lanes.push(EffectLane {
                    slot,
                    param,
                    points: Vec::new(),
                });
                self.effect_lanes.len() - 1
            }
        };
        &mut self.effect_lanes[k].points
    }
}

/// A hosted plug-in insert of a track (CP09h). Its identity in `TrackView::inserts` is the tag `plugin:<effect_id>`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostedView {
    pub effect_id: i64,
    /// Class id (32 hex digits) as listed by the plug-in manager.
    pub uid: String,
    pub name: String,
    pub vendor: String,
    pub instrument: bool,
    /// The plug-in's format as the project names it ("VST3", "LV2", "AU").
    pub format: String,
    /// Why the plug-in does not process now ("" = fine): missing, disabled, faulted ... (set by the application).
    pub problem: String,
    /// The latency the plug-in reports, in samples (`None` = not known: the plug-in is not loaded yet, or it is lost). It is the
    /// plug-in's own figure (plus the pipeline delay of an out-of-process worker), NOT a measured device round trip.
    pub latency_frames: Option<u32>,
    /// Sample rate (Hz) the latency is converted with (0 = not known).
    pub latency_rate: u32,
    /// The plug-in has an active side-chain (key) input: the panel then shows the "SC: ..." button (set by the application).
    pub has_key: bool,
    /// The plug-in's parameters for the generic panel (CP09j), filled by the application (empty until it has read them).
    pub params: Vec<crate::hostparams::HostedParam>,
}

impl HostedView {
    /// "latency 64 samples (1.33 ms at 48 kHz)", "no latency", or "latency not known yet". A bypassed plug-in keeps its delay
    /// (the mixer holds the dry signal back by the same amount so the track stays in time), so the figure is the same.
    pub fn latency_text(&self) -> String {
        match (self.latency_frames, self.latency_rate) {
            (None, _) => "latency not known yet".into(),
            (Some(0), _) => "no latency".into(),
            (Some(n), 0) => format!("latency {n} samples"),
            (Some(n), r) => format!(
                "latency {n} samples ({:.2} ms at {} kHz)",
                n as f64 * 1000.0 / r as f64,
                if r % 1000 == 0 {
                    format!("{}", r / 1000)
                } else {
                    format!("{:.1}", r as f64 / 1000.0)
                }
            ),
        }
    }
}

pub const HOSTED_PREFIX: &str = "plugin:";

pub fn hosted_tag(effect_id: i64) -> String {
    format!("{HOSTED_PREFIX}{effect_id}")
}

pub fn hosted_id(tag: &str) -> Option<i64> {
    tag.strip_prefix(HOSTED_PREFIX)?.parse().ok()
}

impl TrackView {
    /// The hosted plug-in behind insert `i`, if it is one.
    pub fn hosted_at(&self, i: usize) -> Option<&HostedView> {
        let id = hosted_id(self.inserts.get(i)?)?;
        self.hosted.iter().find(|h| h.effect_id == id)
    }
    /// Display name of insert `i` (built-in effect or hosted plug-in).
    pub fn insert_label(&self, i: usize) -> String {
        let Some(tag) = self.inserts.get(i) else {
            return String::new();
        };
        match hosted_id(tag) {
            Some(_) => self
                .hosted_at(i)
                .map_or_else(|| "Plug-in".to_string(), |h| h.name.clone()),
            None => insert_name(tag).to_string(),
        }
    }
    /// The next free effect id for a hosted insert of this strip.
    pub fn next_hosted_id(&self) -> i64 {
        self.hosted
            .iter()
            .map(|h| h.effect_id)
            .chain(self.inserts.iter().filter_map(|t| hosted_id(t)))
            .max()
            .unwrap_or(0)
            .max(self.fx_id_floor)
            + 1
    }
}

/// Display name of an insert kind tag.
pub fn insert_name(tag: &str) -> &str {
    match tag {
        "eq" => "Parametric EQ",
        "compressor" => "Compressor",
        "reverb" => "Reverb",
        "delay" => "Delay",
        "tune" => "YamAar Tune",
        o => yamaar_fxparams::kit::find(o).map_or(o, |k| k.name),
    }
}

impl Default for TrackView {
    fn default() -> Self {
        TrackView {
            minimized: false,
            collapsed: false,
            show_automation: false,
            param: AutoParam::Volume,
            no_lane: Vec::new(),
            volume: Vec::new(),
            pan: Vec::new(),
            effect_lanes: Vec::new(),
            sends: Vec::new(),
            is_return: false,
            is_pattern: false,
            no_sends: false,
            inserts: Vec::new(),
            insert_off: Vec::new(),
            insert_disabled: Vec::new(),
            insert_params: Vec::new(),
            insert_sc: Vec::new(),
            hosted: Vec::new(),
            fx_id_floor: 0,
            input: TrackInput::default(),
            midi: MidiRouting::default(),
            frozen: None,
        }
    }
}

impl TrackView {
    /// Sidechain (source track id, enabled) of insert `i`; id -1 = none.
    pub fn sc_of(&self, i: usize) -> (i64, bool) {
        self.insert_sc.get(i).copied().unwrap_or((-1, true))
    }
    /// Parameters of insert `i` (the effect's defaults when none are stored).
    pub fn params_of(&self, i: usize) -> Vec<f32> {
        let tag = self.inserts.get(i).map_or("", |s| s.as_str());
        let mut p = crate::fxmath::default_params(tag).unwrap_or_default();
        if let Some(v) = self.insert_params.get(i) {
            for (k, x) in v.iter().enumerate().take(p.len()) {
                p[k] = *x;
            }
        }
        p
    }
    /// Makes `insert_params` as long as `inserts` (filling defaults).
    pub fn ensure_params(&mut self) {
        let n = self.inserts.len();
        self.insert_params.resize(n, Vec::new());
        for i in 0..n {
            if self.insert_params[i].is_empty() {
                self.insert_params[i] = self.params_of(i);
            }
        }
    }

    /// The points of the lane shown under the track (`MockTrack::lanePoints`); empty when a send or an insert is gone.
    pub fn points(&self) -> &[AutoPoint] {
        match self.param {
            AutoParam::Volume => &self.volume,
            AutoParam::Pan => &self.pan,
            AutoParam::Send(id) => self
                .sends
                .iter()
                .find(|s| s.id == id)
                .map_or(&[][..], |s| &s.automation),
            AutoParam::Effect { slot, param } => self
                .effect_lanes
                .iter()
                .find(|l| l.slot == slot && l.param == param)
                .map_or(&[][..], |l| &l.points),
        }
    }
    pub fn points_mut(&mut self) -> &mut Vec<AutoPoint> {
        match self.param {
            AutoParam::Volume => &mut self.volume,
            AutoParam::Pan => &mut self.pan,
            AutoParam::Send(id) => match self.sends.iter().position(|s| s.id == id) {
                Some(k) => &mut self.sends[k].automation,
                None => self.empty_lane(),
            },
            AutoParam::Effect { slot, param } => {
                match self
                    .effect_lanes
                    .iter()
                    .position(|l| l.slot == slot && l.param == param)
                {
                    Some(k) => &mut self.effect_lanes[k].points,
                    None => self.empty_lane(),
                }
            }
        }
    }
    pub(super) fn empty_lane(&mut self) -> &mut Vec<AutoPoint> {
        self.no_lane.clear();
        &mut self.no_lane
    }
}

/// Caption in the header's lane area (`TrackHeader::paint`).
pub fn lane_caption(title: &str, l: &TrackView) -> String {
    let mut s = format!("{title} automation");
    if l.points().is_empty() {
        s.push_str(" (double-click the lane to add points)");
    }
    s
}

/// Height of a minimized track and of an automation lane (`MockProject::shownTrackHeight / layoutRows`).
pub const MINIMIZED_H: f32 = 28.0;
pub const AUTOMATION_H: f32 = 56.0;

impl StudioTrack {
    /// Height of the track body: 28 when minimized (never the Master), else its own height.
    pub fn base_h(&self) -> f32 {
        if self.lane.minimized && self.kind != RowKind::Master {
            MINIMIZED_H
        } else {
            self.height
        }
    }
    /// Body plus the automation lane when it is shown (not on a minimized track).
    pub fn total_h(&self) -> f32 {
        self.base_h()
            + if self.lane.show_automation && !self.lane.minimized && self.kind != RowKind::Master {
                AUTOMATION_H
            } else {
                0.0
            }
    }
}

/// Ballistics of one level meter on the 60 dB scale: level, peak hold, clip lamp.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MeterState {
    pub level: (f32, f32),
    pub hold: (f32, f32),
    pub clip: bool,
}

impl MeterState {
    /// Linear peak -> 0..1 on the 60 dB scale.
    pub fn scale(p: f32) -> f32 {
        if p <= 0.0 {
            0.0
        } else {
            ((20.0 * p.log10() + 60.0) / 60.0).clamp(0.0, 1.0)
        }
    }

    /// Feeds linear peaks since the last call: instant attack, 24 dB/s fall, hold falling at 6 dB/s, clip lamp lit by a
    /// peak of 1.0 or more until playback has stopped and the meter is silent. True if anything changed.
    pub fn feed(&mut self, l: f32, r: f32, dt: f32, playing: bool) -> bool {
        let scale = Self::scale;
        let before = *self;
        let (fall, hold_fall) = (24.0 / 60.0 * dt, 6.0 / 60.0 * dt);
        let (a, b) = (scale(l), scale(r));
        self.level = (
            a.max(self.level.0 - fall).max(0.0),
            b.max(self.level.1 - fall).max(0.0),
        );
        self.hold = (
            self.level.0.max(self.hold.0 - hold_fall).max(0.0),
            self.level.1.max(self.hold.1 - hold_fall).max(0.0),
        );
        if l >= 1.0 || r >= 1.0 {
            self.clip = true;
        }
        if !playing && self.level == (0.0, 0.0) {
            self.clip = false;
        }
        before != *self
    }
}

/// Live meters of one insert effect: input / output level on the 60 dB scale (0..1) and gain reduction in dB.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FxMeterState {
    pub input: f32,
    pub output: f32,
    pub gain_reduction: f32,
}

impl FxMeterState {
    /// Feeds peaks since the last call: instant attack, 24 dB/s fall (the gain reduction falls 24 dB/s too).
    /// True if anything changed.
    pub fn feed(&mut self, inp: f32, out: f32, gr_db: f32, dt: f32) -> bool {
        let before = *self;
        let fall = 24.0 / 60.0 * dt;
        let scale = |p: f32| MeterState::scale(p);
        self.input = scale(inp).max(self.input - fall).max(0.0);
        self.output = scale(out).max(self.output - fall).max(0.0);
        self.gain_reduction = gr_db.max(self.gain_reduction - 24.0 * dt).max(0.0);
        if self.gain_reduction < 0.05 {
            self.gain_reduction = 0.0;
        }
        before != *self
    }
}
