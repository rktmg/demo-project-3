//! One menu for every knob and fader (right-click): its automation lane, a new automation clip, and the hardware knob that moves it
//! (MIDI learn, ADR-0028). And the hardware knobs themselves: what they send arrives here and moves the control, records its automation
//! while Automation Write is on, and is one undo step for one movement.

use super::arr::{MenuItem, Popup, PopupKind};
use super::*;
use crate::autorecord::{self, Take};
use crate::strip::Shows;
use yamaar_edit::manager::ProjectCommand as C;
use yamaar_model::autoclip;
use yamaar_model::fx::{self, AutoTarget};
use yamaar_model::ids::ClipId;
use yamaar_model::midimap::{can_learn, Knob};
use yamaar_model::routing::ChannelRef;
use yamaar_model::{strip, EffectKind};

/// Items of the control menu; it can stand at the end of another menu, so the ids stay clear of those.
const SHOW: u32 = 9001;
const NEW_CLIP: u32 = 9002;
const CLEAR: u32 = 9003;
const LEARN: u32 = 9004;
const FORGET: u32 = 9005;
const RETARGET: u32 = 9006;

/// Seconds after the last message of a hardware knob at which its movement is over.
const KNOB_REST: f64 = 0.6;

/// The automation of one control being written (Automation Write is on and the song plays).
#[derive(Clone, Debug)]
pub(super) struct ControlTake {
    target: AutoTarget,
    take: Take,
}

impl StudioApp {
    /// "Vox - Volume", "Insert 3 - Reverb Mix": how the user knows a control.
    pub(super) fn control_name(&self, t: AutoTarget) -> String {
        let Some(p) = self.manager.as_ref().map(|m| m.project()) else {
            return String::new();
        };
        let ch = strip::resolve(p, t.channel());
        let place = match ch {
            ChannelRef::TrackStrip(id) => p.track(id).map_or("?".into(), |t| t.name.clone()),
            ChannelRef::Insert(n) => format!("Insert {n}"),
        };
        let what = match t {
            AutoTarget::Volume(_) => "Volume".into(),
            AutoTarget::Pan(_) => "Pan".into(),
            AutoTarget::Send { send, .. } => {
                let s = strip::strip(p, ch).and_then(|s| s.sends.iter().find(|x| x.id == send));
                let to = s.and_then(|s| p.track(s.return_id));
                format!("Send to {}", to.map_or("?", |t| t.name.as_str()))
            }
            AutoTarget::Effect { effect, param, .. } => {
                let e = strip::strip(p, ch).and_then(|s| s.effects.iter().find(|e| e.id == effect));
                match e {
                    Some(e) if e.kind == EffectKind::Plugin => {
                        self.plugin_param_name(ch, effect, param)
                    }
                    Some(e) => {
                        let tag = e.kind.tag();
                        let name = crate::fxeditor::param_name(tag, param.max(0) as usize);
                        format!("{} {name}", crate::studio::insert_name(tag))
                    }
                    None => "?".into(),
                }
            }
        };
        format!("{place} - {what}")
    }

    fn plugin_param_name(&self, ch: ChannelRef, effect: i64, param: i64) -> String {
        let h = match ch {
            ChannelRef::Insert(n) => self.studio.inserts.plugin(n, effect),
            ChannelRef::TrackStrip(id) => {
                let row = self.studio.tracks.iter().find(|t| t.id == id);
                row.and_then(|t| t.lane.hosted.iter().find(|h| h.effect_id == effect))
            }
        };
        let Some(h) = h else {
            return format!("Parameter {param}");
        };
        match h.params.iter().find(|p| i64::from(p.id) == param) {
            Some(p) => format!("{} {}", h.name, p.name),
            None => format!("{} parameter {param}", h.name),
        }
    }

    /// The id of the effect at chain position `slot` of a channel.
    fn effect_id(&self, ch: ChannelRef, slot: usize) -> Option<i64> {
        let p = self.manager.as_ref()?.project();
        let fx = strip::strip(p, ch)?.effects.iter();
        fx.filter(|e| e.kind != EffectKind::Synth)
            .nth(slot)
            .map(|e| e.id)
    }

    /// The knob, fader or plug-in parameter at a point of the window.
    pub(super) fn control_at(&self, x: f32, y: f32) -> Option<AutoTarget> {
        use crate::fxeditor::editor_layout;
        use crate::mixer::strip_geometry;
        use crate::plugins::editor_rect;
        if !self.is_backed() {
            return None;
        }
        if let Some((row, sx, sw, s, area)) = self.mixer_strip_at(x, y) {
            let g = strip_geometry(sw, area.h, &s);
            let (lx, ly) = (x - sx, y - area.y);
            let ch = ChannelRef::TrackStrip(self.studio.tracks[row].id);
            return match (hit(g.fader, lx, ly), hit(g.pan, lx, ly)) {
                (true, _) => Some(AutoTarget::Volume(ch)),
                (_, true) => Some(AutoTarget::Pan(ch)),
                _ => None,
            };
        }
        let zone = crate::studio::lower_zone_rect();
        if self.studio.open_page != 3 || !hit(zone, x, y) {
            return None;
        }
        let (lx, ly) = (x - zone.x, y - zone.y);
        let card = editor_rect(zone.w, zone.h);
        let (channel, slot, tag, rows) = match self.studio.fx_insert() {
            Some(n) => {
                let u = self.studio.inserts.record(n);
                let slot = self
                    .studio
                    .plugin_sel
                    .min(u.effect_tags.len().checked_sub(1)?);
                let tag = u.effect_tags[slot].clone();
                let h = self.studio.inserts.plugin_of(n, &tag);
                let rows: Option<Vec<u32>> = h.map(|h| h.params.iter().map(|p| p.id).collect());
                (ChannelRef::Insert(n), slot, tag, rows)
            }
            None => {
                let (row, slot, tag) = self.plugin_target()?;
                let t = &self.studio.tracks[row];
                let h = t.lane.hosted_at(slot);
                let rows = h.map(|h| h.params.iter().map(|p| p.id).collect());
                (ChannelRef::TrackStrip(t.id), slot, tag, rows)
            }
        };
        let effect = self.effect_id(channel, slot)?;
        let param = match rows {
            // the name of the parameter (its slider keeps the plug-in panel's own right-click)
            Some(ids) => {
                let first = self.studio.hosted_scroll;
                let r = crate::hostparams::row_at(card, first, ids.len(), lx, ly)?;
                (lx < r.track.x - 4.0).then(|| i64::from(ids[r.index]))?
            }
            None => {
                let lay = editor_layout(card, &tag, self.studio.eq_band);
                let (k, _) = lay.knobs.iter().find(|(_, r)| hit(*r, lx, ly))?;
                *k as i64
            }
        };
        Some(AutoTarget::Effect {
            channel,
            effect,
            param,
        })
    }

    pub(super) fn control_menu(&self, t: AutoTarget) -> Vec<MenuItem> {
        let p = self.manager.as_ref().map(|m| m.project());
        let points = p.and_then(|p| fx::lane_points(p, t)).unwrap_or_default();
        let knob = self.studio.song.knobs.iter().find(|(_, x)| *x == t);
        let learn = match knob {
            Some((k, _)) => format!("MIDI learn (now CC {} on channel {})", k.cc, k.channel),
            None => "MIDI learn: move a knob of your controller".into(),
        };
        let mut items = vec![
            MenuItem::new(SHOW, "Show automation lane"),
            MenuItem::new(NEW_CLIP, "New automation clip"),
            MenuItem::enabled(CLEAR, "Clear automation lane", !points.is_empty()),
        ];
        if self.clip_for_another_control(t).is_some() {
            items.push(MenuItem::new(
                RETARGET,
                "Give this control to the selected automation clip",
            ));
        }
        items.extend([MenuItem::separator(), MenuItem::new(LEARN, &learn)]);
        if knob.is_some() {
            items.push(MenuItem::new(FORGET, "Forget this MIDI knob"));
        }
        items
    }

    /// The selected automation clip when it is the only selected clip and automates something other than `t`.
    fn clip_for_another_control(&self, t: AutoTarget) -> Option<i64> {
        let mut selected = self.studio.clips.iter().filter(|c| c.selected);
        let (clip, None) = (selected.next()?, selected.next()) else {
            return None;
        };
        let shown = self.studio.song.auto_clips.get(&clip.id)?;
        (shown.target != Some(t)).then_some(clip.id)
    }

    pub(super) fn control_context_click(&mut self, x: f32, y: f32) -> bool {
        let Some(t) = self.control_at(x, y) else {
            return false;
        };
        let kind = PopupKind::Control(t);
        self.popup = Some(Popup::new(kind, x, y, 0.0, self.control_menu(t), None));
        true
    }

    /// Carries out an item of [`Self::control_menu`]; false when the item is not one of them.
    pub(super) fn control_action(&mut self, t: AutoTarget, id: u32) -> bool {
        match id {
            SHOW => self.show_automation_of(t),
            NEW_CLIP => self.new_automation_clip(t, None, 0),
            CLEAR => {
                let points = Vec::new();
                self.strip_command(C::SetAutomation { target: t, points });
            }
            LEARN => {
                self.learning = Some(t);
                self.studio.status_message = format!(
                    "MIDI learn: move a knob or fader of your controller for {} (Esc cancels).",
                    self.control_name(t)
                );
            }
            RETARGET => {
                if let Some(clip) = self.clip_for_another_control(t) {
                    let name = self.control_name(t);
                    self.studio.status_message = format!("The clip automates {name} now.");
                    self.strip_command(C::RetargetAutomationClip {
                        clip: ClipId::new(clip),
                        target: t,
                        name,
                    });
                }
            }
            FORGET => self.strip_command(C::SetMidiKnob {
                target: t,
                knob: None,
            }),
            _ => return false,
        }
        true
    }

    /// Opens the lane of a control: under its track in Studio Mode, else in the strip under the tracks.
    pub(super) fn show_automation_of(&mut self, t: AutoTarget) {
        let row = match t.channel() {
            ChannelRef::TrackStrip(id) => self.studio.tracks.iter().position(|x| x.id == id),
            _ => None,
        };
        let plain = |x: &crate::studio::StudioTrack| {
            x.kind != RowKind::Master && !x.lane.is_pattern && !x.lane.is_return
        };
        if let (Some(row), AutoTarget::Effect { effect, param, .. }) =
            (row.filter(|r| plain(&self.studio.tracks[*r])), t)
        {
            let ids = self.fx_ids(row).map(|(_, ids)| ids);
            if let Some(slot) = ids.and_then(|ids| ids.iter().position(|e| *e == effect)) {
                return self.show_effect_lane(row, slot, param as usize);
            }
        }
        let shows = Shows::Lane(t);
        if self.studio.strip.as_ref().is_none_or(|s| s.shows != shows) {
            self.open_strip(shows);
        }
    }

    /// A new automation clip for a control: over the loop range when there is one, else four bars from the playhead (or from
    /// `beat`), holding the value the control has now. The strip opens on it.
    pub(super) fn new_automation_clip(&mut self, t: AutoTarget, beat: Option<f64>, lane: i64) {
        let v = &self.studio.view;
        let bar = f64::from(v.sig_num.max(1));
        let looped = beat.is_none() && v.loop_on && v.loop_end > v.loop_start;
        let (start, length) = if looped {
            (v.loop_start, v.loop_end - v.loop_start)
        } else {
            let at = beat.unwrap_or((v.playhead_beats / bar + 1e-9).floor() * bar);
            (at.max(0.0), 4.0 * bar)
        };
        let name = self.control_name(t);
        self.studio.status_message = format!(
            "New automation clip: {name}. Double-click the strip under the tracks to add points."
        );
        let c = C::AddAutomationClip {
            target: t,
            name,
            start,
            length,
            points: None,
            track: None,
            lane,
        };
        match self.apply_command(c) {
            Ok(()) => self.show_newest_automation_clip(),
            Err(e) => self.studio.status_message = e.to_string(),
        }
    }

    // ---- hardware knobs ----

    /// The knobs that move something, for the host: their messages do not go to the instruments.
    pub fn midi_knobs(&self) -> Vec<Knob> {
        self.studio.song.knobs.iter().map(|(k, _)| *k).collect()
    }

    /// True while MIDI learn waits for a knob: the host then sends every controller message here.
    pub fn midi_learning(&self) -> bool {
        self.learning.is_some()
    }

    pub(super) fn cancel_midi_learn(&mut self) -> bool {
        if self.learning.take().is_none() {
            return false;
        }
        self.studio.status_message = "MIDI learn cancelled.".into();
        true
    }

    /// Controller messages from the devices since the last frame, in order (value 0..=127).
    pub fn midi_knobs_moved(&mut self, moved: &[(Knob, u8)]) {
        if let Some(t) = self.learning {
            let Some((knob, _)) = moved.iter().find(|(k, _)| can_learn(k.cc)) else {
                return;
            };
            self.learning = None;
            let target = t;
            let c = C::SetMidiKnob {
                target,
                knob: Some(*knob),
            };
            self.studio.status_message = format!(
                "{} is moved by CC {} on channel {} now.",
                self.control_name(t),
                knob.cc,
                knob.channel
            );
            return self.strip_command(c);
        }
        if !self.is_backed() || self.drag.is_some() {
            return; // the mouse holds something: its gesture stays one step
        }
        let mut last: Vec<(AutoTarget, f64)> = Vec::new();
        for (knob, value) in moved {
            for (_, t) in self.studio.song.knobs.iter().filter(|(k, _)| k == knob) {
                last.retain(|(x, _)| x != t);
                last.push((*t, f64::from(*value) / 127.0));
            }
        }
        if last.is_empty() {
            return;
        }
        if self.knob_until.is_none() {
            self.gesture = Some((self.mix_for_plugins(), false));
        }
        self.knob_until = Some(self.clock + KNOB_REST);
        for (t, v) in last {
            self.move_control(t, v);
        }
        self.show_model();
    }

    fn move_control(&mut self, t: AutoTarget, v: f64) {
        let p = self.manager.as_ref().map(|m| m.project());
        let hosted = match t {
            AutoTarget::Effect { effect, param, .. } => p
                .and_then(|p| strip::strip(p, t.channel()))
                .and_then(|s| s.effects.iter().find(|e| e.id == effect))
                .filter(|e| e.kind == EffectKind::Plugin)
                .map(|_| (effect, param as u32)),
            _ => None,
        };
        if let Some((effect_id, id)) = hosted {
            let set = |row| PluginRequest::SetParam {
                row,
                effect_id,
                id,
                value: v,
            };
            match t.channel() {
                ChannelRef::Insert(n) => self.ask_insert_plugin(n, set(0)),
                ChannelRef::TrackStrip(track) => {
                    let row = self.studio.tracks.iter().position(|x| x.id == track);
                    if let Some(row) = row {
                        self.plugin_requests.push(set(row));
                    }
                }
            }
        } else {
            let c = C::SetControl {
                target: t,
                value: v,
            };
            if let Err(e) = self.typed_in_gesture(c) {
                self.studio.status_message = e.to_string();
                return;
            }
        }
        self.record_control(t, v);
        let units = crate::strip::value_text(Some(t), v);
        let h = &self.studio.header;
        let follows = h.playing && h.auto_read && !h.auto_write && self.is_automated(t);
        let note = if follows {
            " (it follows its automation while the song plays)"
        } else {
            ""
        };
        self.studio.status_message = format!("{}: {units}{note}", self.control_name(t));
    }

    /// The movement of a hardware knob is over: it becomes one undo step.
    pub(super) fn end_knob_gesture(&mut self) {
        if self.knob_until.take().is_some() {
            self.control_takes.clear();
            self.close_header_gesture();
        }
    }

    // ---- writing automation of any control ----

    /// A control was moved to `v` (0..1) inside the open gesture: written into its lane while Automation Write is on and the song plays.
    pub(super) fn record_control(&mut self, t: AutoTarget, v: f64) {
        let h = &self.studio.header;
        if !h.auto_write || !h.playing || self.studio.pattern_mode {
            return;
        }
        if !self.control_takes.iter().any(|c| c.target == t) {
            let take = Take::default();
            self.control_takes.push(ControlTake { target: t, take });
        }
        let beat = self.studio.view.playhead_beats;
        self.write_take(t, |lane, take| {
            autorecord::write(lane, take, beat, v as f32)
        });
    }

    fn write_take(
        &mut self,
        t: AutoTarget,
        f: impl FnOnce(&mut Vec<crate::studio::AutoPoint>, &mut Take) -> bool,
    ) {
        let p = self.manager.as_ref().map(|m| m.project());
        let Some(now) = p.and_then(|p| fx::lane_full(p, t)) else {
            return;
        };
        let Some(c) = self.control_takes.iter_mut().find(|c| c.target == t) else {
            return;
        };
        let mut lane: Vec<crate::studio::AutoPoint> = now
            .iter()
            .map(|q| crate::studio::AutoPoint {
                beat: q.beat,
                value: q.value as f32,
            })
            .collect();
        f(&mut lane, &mut c.take);
        let points: Vec<fx::AutoPoint> = lane_typed::clean(&lane)
            .iter()
            .map(|q| {
                // a point that was there keeps its shape
                let old = now.iter().find(|o| (o.beat - q.beat).abs() < 1e-9);
                fx::AutoPoint {
                    beat: q.beat,
                    value: old
                        .filter(|o| o.value as f32 == q.value)
                        .map_or(f64::from(q.value), |o| o.value),
                    curve: old.and_then(|o| o.curve).or(Some(fx::Curve::Linear)),
                }
            })
            .collect();
        if points != now {
            if let Err(e) = self.typed_in_gesture(C::SetAutomation { target: t, points }) {
                self.studio.status_message = e.to_string();
            }
        }
    }

    /// Every tick: a control that is still held goes on writing its value; the end of a knob's movement is noticed.
    pub(super) fn tick_controls(&mut self, dt: f64) {
        let running = self.studio.header.auto_write && self.studio.header.playing;
        if !running || self.gesture.is_none() {
            self.control_takes.clear();
        }
        let (mode, beat) = (
            self.studio.header.auto_mode,
            self.studio.view.playhead_beats,
        );
        let open: Vec<AutoTarget> = self.control_takes.iter().map(|c| c.target).collect();
        for t in open {
            self.write_take(t, |lane, take| {
                autorecord::hold(lane, take, beat, dt, mode, true)
            });
        }
        self.control_takes.retain(|c| c.take.open);
        if self.knob_until.is_some_and(|t| self.clock >= t) {
            self.end_knob_gesture();
        }
    }

    fn is_automated(&self, t: AutoTarget) -> bool {
        self.manager
            .as_ref()
            .is_some_and(|m| autoclip::is_automated(m.project(), t))
    }
}
