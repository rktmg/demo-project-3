//! Channel Rack edits as typed project commands (format v22, ADR-0008): channel volume / pan / Mute / Solo, output route and
//! Insert, steps and velocities, add / delete channel, add / rename pattern. The project validates and applies them; the rack then
//! shows what the project holds. With no project open (the demo) the callers edit the view as before.

use super::*;
use yamaar_edit::manager::ProjectCommand as C;
use yamaar_model::ids::{ChannelId, InsertNo, PatternId, TrackId};
use yamaar_model::rack::{ChannelParams, Output, Rack};

impl StudioApp {
    fn model_rack(&self) -> Option<Rack> {
        if !self.is_backed() {
            return None;
        }
        Rack::read(&self.manager.as_ref()?.project().raw)
    }

    /// Applies `c` inside the open gesture and shows the result. `Some(true)` applied, `Some(false)` refused (status says why),
    /// `None` when the rack is not backed by a project.
    fn rack_cmd(&mut self, c: C) -> Option<bool> {
        self.model_rack()?;
        Some(match self.typed_in_gesture(c) {
            Ok(()) => true,
            Err(e) => {
                self.studio.status_message = e.to_string();
                false
            }
        })
    }

    /// Applies `c` as its own undo step (a menu choice, a prompt, a double click: no gesture is open) and shows the result.
    fn rack_cmd_own(&mut self, c: C) -> Option<bool> {
        self.model_rack()?;
        Some(match self.apply_command(c) {
            Ok(()) => true,
            Err(e) => {
                self.studio.status_message = e.to_string();
                false
            }
        })
    }

    /// Makes the view of channel `id` show the channel as the project holds it.
    fn refresh_rack_channel(&mut self, id: i64) {
        let Some(m) = self.model_rack() else { return };
        let Some(mc) = m.channel(ChannelId::new(id)) else {
            return;
        };
        let Some(v) = self.studio.rack.channels.iter_mut().find(|c| c.id == id) else {
            return;
        };
        v.volume = mc.volume as f32;
        v.pan = mc.pan as f32;
        v.mute = mc.mute;
        v.solo = mc.solo;
        match mc.output {
            Output::Master => (v.insert, v.route_track) = (0, -1),
            Output::Track(t) => (v.insert, v.route_track) = (0, t.get()),
            Output::Insert(n) => {
                v.insert = n.get();
                v.route_track = mc
                    .raw
                    .get("routeTrackId")
                    .map_or(-1, |x| x.f64_or(-1.0) as i64);
            }
        }
    }

    /// Makes the view of pattern `id` show its step rows as the project holds them.
    fn refresh_rack_pattern(&mut self, id: i64) {
        let Some(m) = self.model_rack() else { return };
        let Some(mp) = m.pattern(PatternId::new(id)) else {
            return;
        };
        let Some(v) = self.studio.rack.patterns.iter_mut().find(|p| p.id == id) else {
            return;
        };
        v.rows = mp
            .rows
            .iter()
            .filter(|r| !r.steps.is_empty())
            .map(|r| crate::rack::RackRow {
                channel: r.channel.get(),
                steps: r
                    .steps
                    .iter()
                    .filter(|s| s.index < crate::rack::MAX_STEPS)
                    .map(|s| (s.index, s.velocity.clamp(1, 127) as i32, s.on))
                    .collect(),
            })
            .collect();
    }

    /// Volume / pan / Mute / Solo of channel row `i`: `f` changes the values the view holds, the project gets them as one command.
    /// False when the rack is not backed (the caller edits the view).
    pub(super) fn rack_channel_set(
        &mut self,
        i: usize,
        f: impl FnOnce(&mut ChannelParams),
    ) -> bool {
        let Some(c) = self.studio.rack.channels.get(i) else {
            return false;
        };
        let id = c.id;
        let mut p = ChannelParams {
            volume: f64::from(c.volume),
            pan: f64::from(c.pan),
            mute: c.mute,
            solo: c.solo,
        };
        f(&mut p);
        p.volume = p.volume.clamp(0.0, 1.25);
        p.pan = p.pan.clamp(-1.0, 1.0);
        let cmd = C::SetChannel {
            channel: ChannelId::new(id),
            params: p,
        };
        match self.rack_cmd(cmd) {
            None => false,
            Some(_) => {
                self.refresh_rack_channel(id);
                true
            }
        }
    }

    /// Sets a step of the selected pattern as a command. `Some(changed)` when handled, `None` for the demo.
    pub(super) fn rack_step_set(
        &mut self,
        channel: i64,
        k: usize,
        on: bool,
        velocity: Option<i32>,
    ) -> Option<bool> {
        self.model_rack()?;
        let pat = self.studio.rack.pattern()?.id;
        let (was_on, was_vel) = self.studio.rack.step(channel, k);
        let vel = velocity.map_or(was_vel, |v| v.clamp(1, 127));
        if (was_on, was_vel) == (on, vel) || k >= self.studio.rack.pattern()?.steps {
            return Some(false);
        }
        if !self.studio.rack.channels.iter().any(|c| c.id == channel) {
            return Some(false);
        }
        let cmd = C::SetStep {
            pattern: PatternId::new(pat),
            channel: ChannelId::new(channel),
            step: k,
            state: Some((i64::from(vel), on)),
        };
        let done = self.rack_cmd(cmd)?;
        if done {
            self.refresh_rack_pattern(pat);
        }
        Some(done)
    }

    /// Routes channel `ch` to track `track` (-1 = Master). False when the rack is not backed.
    pub(super) fn rack_route_set(&mut self, ch: i64, track: i64) -> bool {
        let output = if track < 0 {
            Output::Master
        } else {
            Output::Track(TrackId::new(track))
        };
        self.rack_output(ch, output, true) // a menu choice
    }

    fn rack_output(&mut self, ch: i64, output: Output, own_step: bool) -> bool {
        let cmd = C::SetChannelOutput {
            channel: ChannelId::new(ch),
            output,
        };
        let r = if own_step {
            self.rack_cmd_own(cmd)
        } else {
            self.rack_cmd(cmd)
        };
        match r {
            None => false,
            Some(_) => {
                self.refresh_rack_channel(ch);
                true
            }
        }
    }

    /// The Insert selector of a channel: `v` > 0 plays it into Insert `v`, 0 back to its route. `Some(ok)` when handled.
    pub(super) fn rack_insert_set(&mut self, ch: i64, v: i64) -> Option<bool> {
        let m = self.model_rack()?;
        let mc = m.channel(ChannelId::new(ch))?;
        let output = match InsertNo::new(v) {
            Some(n) => Output::Insert(n),
            None if v == 0 => {
                let route = mc
                    .raw
                    .get("routeTrackId")
                    .map_or(-1, |x| x.f64_or(-1.0) as i64);
                if route >= 0 {
                    Output::Track(TrackId::new(route))
                } else {
                    Output::Master
                }
            }
            None => return Some(false),
        };
        Some(self.rack_output(ch, output, false)) // the end of a selector drag: inside its gesture
    }

    /// Adds a channel of `source`. `Some(new id)` when handled.
    pub(super) fn rack_channel_add(&mut self, source: &str) -> Option<Option<i64>> {
        self.model_rack()?;
        let (name, colour) = crate::rack::DRUM_SOURCES
            .iter()
            .find(|d| d.0 == source)
            .map(|d| (d.1.to_string(), d.2))
            .unwrap_or_else(|| ("Synth".to_string(), 0xff9ccc65));
        let cmd = C::AddChannel {
            name,
            source: source.into(),
            colour,
            sample: None,
        };
        let done = self.rack_cmd_own(cmd)?;
        if !done {
            return Some(None);
        }
        let id = self.model_rack()?.channels.iter().map(|c| c.id.get()).max();
        Some(id)
    }

    /// Deletes channel `ch` when it has no steps or notes (a channel with content takes the view path, which removes its rows
    /// together with it as one validated rack change). `Some(handled)`.
    pub(super) fn rack_channel_delete(&mut self, ch: i64) -> Option<bool> {
        let m = self.model_rack()?;
        let id = ChannelId::new(ch);
        let busy = m.patterns.iter().any(|p| {
            p.rows
                .iter()
                .any(|r| r.channel == id && !r.steps.is_empty())
                || p.note_sets
                    .iter()
                    .any(|s| s.channel == id && !s.notes.is_empty())
        });
        if busy {
            return None;
        }
        self.rack_cmd_own(C::DeleteChannel { channel: id })
    }

    /// Adds a pattern and selects it. `Some(new id)` when handled.
    pub(super) fn rack_pattern_add(&mut self) -> Option<Option<i64>> {
        self.model_rack()?;
        if !self.rack_cmd_own(C::AddPattern)? {
            return Some(None);
        }
        let id = self
            .model_rack()?
            .patterns
            .iter()
            .map(|p| p.id.get())
            .max()?;
        self.studio.rack.selected_pattern = id;
        Some(Some(id))
    }

    /// Renames pattern `id` and the clips that play it as ONE command. `Some(ok)` when handled.
    pub(super) fn rack_pattern_rename(&mut self, id: i64, name: &str) -> Option<bool> {
        let m = self.manager.as_ref().filter(|_| self.is_backed())?;
        let proj = m.project();
        Rack::read(&proj.raw)?;
        let new = name.trim().to_string();
        let mut list = vec![C::RenamePattern {
            pattern: PatternId::new(id),
            name: new.clone(),
        }];
        let renamed: Vec<_> = proj
            .clips
            .iter()
            .filter(|c| yamaar_model::patterns::pattern_of(c) == Some(id) && c.name != new)
            .map(|c| yamaar_model::Clip {
                name: new.clone(),
                ..c.clone()
            })
            .collect();
        if !renamed.is_empty() {
            list.push(C::SetClips { clips: renamed });
        }
        self.rack_cmd_own(C::Batch(list))
    }
}
