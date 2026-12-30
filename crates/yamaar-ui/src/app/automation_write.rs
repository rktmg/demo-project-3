//! Automation Write (`HeaderBar::writeBtn`, `MockProject::recordAutomationValue / tickAutomationRecording /
//! endAutomationTakes`): with the button on and the transport running, moving a fader or a pan knob writes the value at the
//! playhead into that parameter's lane. The rules of a take are in `crate::autorecord`; this file connects them to the
//! controls. Mixer fader, pan, insert-effect knobs and send levels (the Sends editor's slider).

use super::arr::{MenuItem, Popup, PopupKind};
use super::*;
use crate::autorecord::{self, Mode, Take};
use crate::studio::AutoParam;

const MODE_WRITE: u32 = 1;
const MODE_TOUCH: u32 = 2;
const MODE_LATCH: u32 = 3;
const HEADING: u32 = 4;

/// The button's place in the header.
pub(crate) const BUTTON: Rect = Rect {
    x: 1090.0,
    y: 10.0,
    w: 30.0,
    h: 32.0,
};

/// What a take records into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Target {
    Volume,
    Pan,
    /// Parameter `param` of insert `slot`.
    Effect {
        slot: usize,
        param: usize,
    },
    /// The level of send `send` (its id).
    Send {
        send: i64,
    },
}

impl Target {
    fn of(param: AutoParam) -> Target {
        match param {
            AutoParam::Volume => Target::Volume,
            AutoParam::Pan => Target::Pan,
            AutoParam::Send(send) => Target::Send { send },
            AutoParam::Effect { slot, param } => Target::Effect { slot, param },
        }
    }

    /// The lane that shows this target (`showAutomationOf` + `automationParam`).
    fn shown_as(self) -> AutoParam {
        match self {
            Target::Volume => AutoParam::Volume,
            Target::Pan => AutoParam::Pan,
            Target::Effect { slot, param } => AutoParam::Effect { slot, param },
            Target::Send { send } => AutoParam::Send(send),
        }
    }
}

/// One control being recorded (`MockProject::AutoTake`). The track is found by id, so row changes do not matter.
#[derive(Clone, Debug)]
pub(crate) struct AutoTake {
    track: i64,
    target: Target,
    take: Take,
}

/// The lane a target records into.
/// (`None` for the lane of a send that has been removed.)
fn lane_of(
    tr: &mut crate::studio::StudioTrack,
    t: Target,
) -> Option<&mut Vec<crate::studio::AutoPoint>> {
    Some(match t {
        Target::Volume => &mut tr.lane.volume,
        Target::Pan => &mut tr.lane.pan,
        Target::Effect { slot, param } => tr.lane.effect_lane_mut(slot, param),
        Target::Send { send } => &mut tr.lane.sends.iter_mut().find(|s| s.id == send)?.automation,
    })
}

/// Volume 0..1.25 and pan -1..1 as the lane's 0..1 (`parameterToAutomation`).
pub(crate) fn to_lane(param: AutoParam, value: f32) -> f32 {
    let v = match param {
        AutoParam::Volume | AutoParam::Send(_) => value / 1.25,
        AutoParam::Pan => (value + 1.0) * 0.5,
        AutoParam::Effect { .. } => value,
    };
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.5
    }
}

impl StudioApp {
    /// Right button on the header's Automation Write button: the mode menu.
    pub(super) fn automation_context_click(&mut self, x: f32, y: f32) -> bool {
        if !hit(BUTTON, x, y) {
            return false;
        }
        let m = self.studio.header.auto_mode;
        let items = vec![
            MenuItem::enabled(HEADING, "Automation Write mode", false), // the title (a greyed entry: id 0 would be a line),
            MenuItem::ticked(
                MODE_WRITE,
                "Write: records while you move a control",
                true,
                m == Mode::Write,
            ),
            MenuItem::ticked(
                MODE_TOUCH,
                "Touch: records only while you hold a control, then returns to the old automation",
                true,
                m == Mode::Touch,
            ),
            MenuItem::ticked(
                MODE_LATCH,
                "Latch: starts at the first touch and records until you stop",
                true,
                m == Mode::Latch,
            ),
        ];
        self.popup = Some(Popup::new(
            PopupKind::AutomationMode,
            x,
            y,
            0.0,
            items,
            None,
        ));
        true
    }

    pub(super) fn automation_mode_action(&mut self, id: u32) {
        let mode = match id {
            MODE_WRITE => Mode::Write,
            MODE_TOUCH => Mode::Touch,
            MODE_LATCH => Mode::Latch,
            _ => return,
        };
        if self.studio.header.auto_mode == mode {
            return;
        }
        self.studio.header.auto_mode = mode;
        self.studio.status_message = match mode {
            Mode::Touch => "Automation Touch: a control records only while you hold it; when you let go it returns to the automation that was there.",
            Mode::Latch => "Automation Latch: the first touch of a control starts recording and it goes on with the last value until you stop.",
            Mode::Write => "Automation Write: a control records while you move it and stops when it has been still for half a second.",
        }
        .into();
    }

    /// A fader or pan was moved to `value`: records it when Automation Write is on and the transport runs.
    pub(super) fn record_automation(&mut self, row: usize, param: AutoParam, value: f32) {
        self.record_target(row, Target::of(param), to_lane(param, value));
    }

    /// A knob of insert `slot` was moved: records the value it now has (already 0..1).
    pub(super) fn record_effect_param(&mut self, row: usize, slot: usize, param: usize) {
        let Some(v) = self
            .studio
            .tracks
            .get(row)
            .and_then(|t| t.lane.insert_params.get(slot))
            .and_then(|p| p.get(param))
            .copied()
        else {
            return;
        };
        self.record_target(row, Target::Effect { slot, param }, v);
    }

    /// A slider of the parameter panel of the hosted insert `slot` was moved to `v` (normalised): records it. The lane's
    /// parameter is the plug-in's parameter id.
    pub(super) fn record_hosted_param(&mut self, row: usize, slot: usize, id: u32, v: f32) {
        self.record_target(
            row,
            Target::Effect {
                slot,
                param: id as usize,
            },
            v.clamp(0.0, 1.0),
        );
    }

    /// A send's level slider was moved: records it (`MockProject::recordSendAutomation`).
    pub(super) fn record_send(&mut self, row: usize, send: i64, lane_value: f32) {
        self.record_target(row, Target::Send { send }, lane_value);
    }

    /// `MockProject::recordAutomationValue`: `lane_value` is the 0..1 lane value.
    fn record_target(&mut self, row: usize, target: Target, lane_value: f32) {
        let st = &mut self.studio;
        if !st.header.auto_write || !st.header.playing {
            return;
        }
        let Some(tr) = st.tracks.get_mut(row) else {
            return;
        };
        if tr.kind == crate::arrangement::RowKind::Master {
            return; // the Master row has no lane
        }
        let id = tr.id;
        let at = match self
            .auto_takes
            .iter()
            .position(|a| a.track == id && a.target == target)
        {
            Some(k) => k,
            None => {
                self.auto_takes.push(AutoTake {
                    track: id,
                    target,
                    take: Take::default(),
                });
                self.auto_takes.len() - 1
            }
        };
        let take = &mut self.auto_takes[at].take;
        if take.open {
            // the touch that started this take already made the undo step ("one undo step for each touch")
            if let Some((_, pushed)) = self.gesture.as_mut() {
                *pushed = true;
            }
        } else {
            // show what is being recorded, under the track
            tr.lane.show_automation = true;
            tr.lane.param = target.shown_as();
        }
        if let Some(lane) = lane_of(tr, target) {
            autorecord::write(lane, take, st.view.playhead_beats, lane_value);
        }
    }

    /// Every tick (`tickAutomationRecording`): open takes follow the playhead and end by the mode's rule; when the transport
    /// has stopped they end here.
    pub(super) fn tick_automation(&mut self, dt: f64) {
        if self.auto_takes.is_empty() {
            return;
        }
        if !self.studio.header.auto_write || !self.studio.header.playing {
            let announce = self.studio.header.auto_write;
            end_takes(&mut self.studio, &mut self.auto_takes, announce);
            return;
        }
        let (mode, beat) = (
            self.studio.header.auto_mode,
            self.studio.view.playhead_beats,
        );
        let drag = self.drag.clone();
        // the parameter panel's slider being held: (row, slot, parameter id)
        let held_hosted = match &drag {
            Some(Drag::HostedParam(row, eid, idx, _)) => {
                self.studio.tracks.get(*row).and_then(|t| {
                    let slot = t.lane.slot_of_hosted(*eid)?;
                    let id = t
                        .lane
                        .hosted
                        .iter()
                        .find(|h| h.effect_id == *eid)?
                        .params
                        .get(*idx)?
                        .id;
                    Some((*row, slot, id as usize))
                })
            }
            _ => None,
        };
        let holds = |row: usize, t: Target| match (&drag, t) {
            (Some(Drag::Fader(i, _)), Target::Volume) | (Some(Drag::Pan(i, ..)), Target::Pan) => {
                *i == row
            }
            (Some(Drag::SendLevel(i, s, _)), Target::Send { send }) => *i == row && *s == send,
            (Some(Drag::FxKnob(i, s, p, ..)), Target::Effect { slot, param }) => {
                (*i, *s, *p) == (row, slot, param)
            }
            // an EQ node drives the frequency (3 b) and gain (3 b + 1) of its band
            (Some(Drag::HostedParam(..)), Target::Effect { slot, param }) => {
                held_hosted == Some((row, slot, param))
            }
            (Some(Drag::EqNode(i, s, b, _)), Target::Effect { slot, param }) => {
                *i == row && *s == slot && (param == b * 3 || param == b * 3 + 1)
            }
            _ => false,
        };
        let tracks = &mut self.studio.tracks;
        self.auto_takes.retain_mut(|a| {
            let Some(row) = tracks.iter().position(|t| t.id == a.track) else {
                return false;
            };
            let is_held = holds(row, a.target);
            let Some(lane) = lane_of(&mut tracks[row], a.target) else {
                return false; // the send was removed while its take was open
            };
            autorecord::hold(lane, &mut a.take, beat, dt, mode, is_held);
            a.take.open
        });
    }
}

/// The button was switched to `on` (`MockProject::setAutomationWrite`; the header already holds the new state).
pub(super) fn switched(st: &mut crate::studio::StudioState, takes: &mut Vec<AutoTake>, on: bool) {
    if on {
        st.status_message = if st.header.playing {
            "Automation write on: move a fader or pan to record it."
        } else {
            "Automation write on: press play, then move a fader or pan to record it."
        }
        .into();
    } else {
        end_takes(st, takes, true);
    }
}

/// `MockProject::endAutomationTakes`: ends every take; with `announce`, says how many points the open takes wrote.
pub(super) fn end_takes(
    st: &mut crate::studio::StudioState,
    takes: &mut Vec<AutoTake>,
    announce: bool,
) {
    let points: usize = takes
        .iter()
        .filter(|a| a.take.open)
        .map(|a| a.take.written)
        .sum();
    takes.clear();
    if announce {
        st.status_message = if points > 0 {
            format!(
                "Automation write stopped: {points} {} recorded. Undo removes the last take.",
                if points == 1 { "point" } else { "points" }
            )
        } else {
            "Automation write off.".into()
        };
    }
}
