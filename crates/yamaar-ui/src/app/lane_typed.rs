//! Automation lanes as typed project commands (ADR-0008, family 5). Every change to a lane the Studio shows (recording a take,
//! a point added, dragged or deleted, Clear) reaches the project here as `SetAutomation`: the project checks the points and
//! keeps the curve shape of a point whose beat is unchanged. The one place all those edits pass is the start of
//! `sync_to_model`, so no editing site can skip the check.

use super::*;
use yamaar_edit::manager::ProjectCommand as C;
use yamaar_model::fx::{self, AutoPoint as MP, AutoTarget};
use yamaar_model::ids::TrackId;
use yamaar_model::{EffectKind, TrackKind};

/// The view's points as valid project points: finite beats >= 0, values 0..1, increasing beats (a later point at the same
/// beat replaces the earlier one).
pub(super) fn clean(pts: &[crate::studio::AutoPoint]) -> Vec<crate::studio::AutoPoint> {
    let mut v: Vec<_> = pts
        .iter()
        .filter(|p| p.beat.is_finite() && p.value.is_finite())
        .map(|p| crate::studio::AutoPoint {
            beat: p.beat.max(0.0),
            value: p.value.clamp(0.0, 1.0),
        })
        .collect();
    v.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    let mut out: Vec<crate::studio::AutoPoint> = Vec::with_capacity(v.len());
    for p in v {
        match out.last_mut() {
            Some(l) if l.beat == p.beat => *l = p,
            _ => out.push(p),
        }
    }
    out
}

fn same(view: &[crate::studio::AutoPoint], proj: &[(f64, f64)]) -> bool {
    view.len() == proj.len()
        && view
            .iter()
            .zip(proj)
            .all(|(a, b)| a.beat == b.0 && a.value == b.1 as f32)
}

/// The point-level command that turns the project's lane `now` into `points` when exactly ONE point was added, deleted or moved
/// (a moved point keeps its curve shape); `None` for any other change (a take, a range drag, Clear), which is `SetAutomation`.
fn point_command(target: AutoTarget, now: &[(f64, f64)], points: &[MP]) -> Option<C> {
    let eq = |a: &(f64, f64), b: &MP| a.0 == b.beat && a.1 == b.value;
    if points.len() == now.len() + 1 {
        let i = (0..points.len()).find(|&i| i >= now.len() || !eq(&now[i], &points[i]))?;
        let rest_same = now[i..].iter().zip(&points[i + 1..]).all(|(a, b)| eq(a, b));
        return rest_same.then(|| C::AddAutomationPoint {
            target,
            point: points[i],
        });
    }
    if points.len() + 1 == now.len() {
        let i = (0..now.len()).find(|&i| i >= points.len() || !eq(&now[i], &points[i]))?;
        let rest_same = now[i + 1..].iter().zip(&points[i..]).all(|(a, b)| eq(a, b));
        return rest_same.then_some(C::DeleteAutomationPoint { target, index: i });
    }
    if points.len() == now.len() {
        let diff: Vec<usize> = (0..now.len())
            .filter(|&i| !eq(&now[i], &points[i]))
            .collect();
        if let [i] = diff[..] {
            return Some(C::MoveAutomationPoint {
                target,
                index: i,
                beat: points[i].beat,
                value: points[i].value,
            });
        }
    }
    None
}

/// A lane of the view that is shown for a project target.
enum Slot {
    Volume,
    Pan,
    Send(i64),
    Effect(usize, usize),
}

impl StudioApp {
    /// Brings the project's lanes to what the Studio shows, through `SetAutomation`. No history step of its own: it runs inside
    /// the gesture that changed the lane (or between gestures, like the mirror it precedes).
    pub(super) fn reconcile_automation(&mut self) -> bool {
        if !self.is_backed() {
            return false;
        }
        let (Some(m), studio) = (self.manager.as_mut(), &mut self.studio) else {
            return false;
        };
        let mut any = false;
        let mut said: Option<String> = None;
        for tr in studio.tracks.iter_mut() {
            if tr.kind == crate::arrangement::RowKind::Master {
                continue;
            }
            let tid = TrackId::new(tr.id);
            let Some(pt) = m.project().track(tr.id) else {
                continue;
            };
            if pt.kind == TrackKind::Master || pt.kind == TrackKind::Folder {
                continue;
            }
            // (project target, which view lane)
            let mut work: Vec<(AutoTarget, Slot)> = vec![
                (AutoTarget::Volume(tid.into()), Slot::Volume),
                (AutoTarget::Pan(tid.into()), Slot::Pan),
            ];
            for s in &tr.lane.sends {
                work.push((
                    AutoTarget::Send {
                        channel: tid.into(),
                        send: s.id,
                    },
                    Slot::Send(s.id),
                ));
            }
            let ids: Vec<i64> = pt
                .effects
                .iter()
                .filter(|e| e.kind != EffectKind::Synth)
                .map(|e| e.id)
                .collect();
            if ids.len() == tr.lane.inserts.len() {
                let mut keys: Vec<(usize, usize)> = tr
                    .lane
                    .effect_lanes
                    .iter()
                    .map(|l| (l.slot, l.param))
                    .collect();
                for (slot, &eid) in ids.iter().enumerate() {
                    for p in fx::lane_params(m.project(), tid.into(), eid) {
                        if p >= 0 {
                            keys.push((slot, p as usize));
                        }
                    }
                }
                keys.sort_unstable();
                keys.dedup();
                for (slot, param) in keys {
                    if let Some(&effect) = ids.get(slot) {
                        work.push((
                            AutoTarget::Effect {
                                channel: tid.into(),
                                effect,
                                param: param as i64,
                            },
                            Slot::Effect(slot, param),
                        ));
                    }
                }
            }
            for (target, slot) in work {
                let Some(now) = fx::lane_points(m.project(), target) else {
                    continue;
                };
                let view: Vec<crate::studio::AutoPoint> = match &slot {
                    Slot::Volume => tr.lane.volume.clone(),
                    Slot::Pan => tr.lane.pan.clone(),
                    Slot::Send(id) => tr
                        .lane
                        .sends
                        .iter()
                        .find(|s| s.id == *id)
                        .map(|s| s.automation.clone())
                        .unwrap_or_default(),
                    Slot::Effect(s, p) => tr
                        .lane
                        .effect_lanes
                        .iter()
                        .find(|l| l.slot == *s && l.param == *p)
                        .map(|l| l.points.clone())
                        .unwrap_or_default(),
                };
                if same(&view, &now) {
                    continue;
                }
                let cleaned = clean(&view);
                let points: Vec<MP> = cleaned
                    .iter()
                    .map(|p| MP {
                        beat: p.beat,
                        value: f64::from(p.value),
                        curve: None,
                    })
                    .collect();
                let cmd = point_command(target, &now, &points)
                    .unwrap_or(C::SetAutomation { target, points });
                let shown = match m.apply_in_gesture(cmd) {
                    Ok(()) => {
                        any = true;
                        cleaned
                    }
                    Err(e) => {
                        said = Some(e.to_string());
                        // refused: the lane goes back to what the project holds
                        now.iter()
                            .map(|(b, v)| crate::studio::AutoPoint {
                                beat: *b,
                                value: *v as f32,
                            })
                            .collect()
                    }
                };
                match slot {
                    Slot::Volume => tr.lane.volume = shown,
                    Slot::Pan => tr.lane.pan = shown,
                    Slot::Send(id) => {
                        if let Some(s) = tr.lane.sends.iter_mut().find(|s| s.id == id) {
                            s.automation = shown;
                        }
                    }
                    Slot::Effect(s, p) => {
                        if shown.is_empty() {
                            tr.lane
                                .effect_lanes
                                .retain(|l| !(l.slot == s && l.param == p));
                        } else {
                            *tr.lane.effect_lane_mut(s, p) = shown;
                        }
                    }
                }
            }
        }
        if let Some(s) = said {
            studio.status_message = s;
        }
        any
    }
}
