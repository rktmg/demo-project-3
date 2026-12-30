//! P1 edit layer: an edit of the [`Project`] is a [`Command`] that is applied to the project and returns the command that
//! undoes it, and a [`History`] that keeps those inverses, bounded and coalesced (one step per drag).
//!
//! Scope of this first slice: track parameters (fader, pan, mute, solo). The GUI does not use it yet: it still keeps
//! whole-model snapshots (`yamaar-ui` `Mix`, 60 steps). Moving the GUI over command by command (clips, effects and sends,
//! lanes, rack) is the rest of roadmap P1.

pub mod manager;
use yamaar_core::limits::MAX_UNDO_STEPS;
use yamaar_model::Project;

/// One edit of the project.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    SetVolume { track: i64, value: f64 },
    SetPan { track: i64, value: f64 },
    SetMute { track: i64, value: bool },
    SetSolo { track: i64, value: bool },
    SetArm { track: i64, value: bool },
}

/// Why a command was not applied. The project is unchanged then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditError {
    NoSuchTrack(i64),
    /// A number that is not finite.
    BadValue,
}

impl Command {
    /// The track the command edits.
    pub fn track(&self) -> i64 {
        match self {
            Command::SetVolume { track, .. }
            | Command::SetPan { track, .. }
            | Command::SetMute { track, .. }
            | Command::SetSolo { track, .. }
            | Command::SetArm { track, .. } => *track,
        }
    }

    /// Applies the command and returns the command that restores what it replaced.
    pub fn apply(&self, p: &mut Project) -> Result<Command, EditError> {
        let id = self.track();
        let t = p.track_mut(id).ok_or(EditError::NoSuchTrack(id))?;
        match *self {
            Command::SetVolume { value, .. } => {
                if !value.is_finite() {
                    return Err(EditError::BadValue);
                }
                let old = std::mem::replace(&mut t.volume, value);
                Ok(Command::SetVolume {
                    track: id,
                    value: old,
                })
            }
            Command::SetPan { value, .. } => {
                if !value.is_finite() {
                    return Err(EditError::BadValue);
                }
                let old = std::mem::replace(&mut t.pan, value);
                Ok(Command::SetPan {
                    track: id,
                    value: old,
                })
            }
            Command::SetMute { value, .. } => {
                let old = std::mem::replace(&mut t.mute, value);
                Ok(Command::SetMute {
                    track: id,
                    value: old,
                })
            }
            Command::SetSolo { value, .. } => {
                let old = std::mem::replace(&mut t.solo, value);
                Ok(Command::SetSolo {
                    track: id,
                    value: old,
                })
            }
            Command::SetArm { value, .. } => {
                let old = std::mem::replace(&mut t.armed, value);
                Ok(Command::SetArm {
                    track: id,
                    value: old,
                })
            }
        }
    }

    /// Whether `next`, made right after `self` on the same control, is part of the same drag (so the two are one step).
    fn coalesces_with(&self, next: &Command) -> bool {
        matches!(
            (self, next),
            (Command::SetVolume { track: a, .. }, Command::SetVolume { track: b, .. })
                | (Command::SetPan { track: a, .. }, Command::SetPan { track: b, .. })
                if a == b
        )
    }
}

/// Bounded undo / redo of commands.
#[derive(Debug)]
pub struct History {
    /// (inverse command, redo command) per step, oldest first.
    undo: Vec<(Command, Command)>,
    redo: Vec<(Command, Command)>,
    max: usize,
    /// The newest step may still absorb the next command of the same drag.
    open: bool,
}

impl Default for History {
    fn default() -> Self {
        History::with_limit(MAX_UNDO_STEPS)
    }
}

impl History {
    pub fn with_limit(max: usize) -> History {
        History {
            undo: Vec::new(),
            redo: Vec::new(),
            max: max.max(1),
            open: false,
        }
    }

    /// Applies `c` to `p` and records it. With `coalesce`, a command on the same control as the previous step (and no
    /// [`History::close`] in between) joins that step instead of adding one, so a whole drag is one undo.
    pub fn apply(&mut self, p: &mut Project, c: Command, coalesce: bool) -> Result<(), EditError> {
        let inverse = c.apply(p)?;
        self.redo.clear();
        if coalesce && self.open {
            if let Some((_, last_redo)) = self.undo.last_mut() {
                if last_redo.coalesces_with(&c) {
                    *last_redo = c; // the step's inverse (the value before the drag) stays
                    return Ok(());
                }
            }
        }
        self.undo.push((inverse, c));
        if self.undo.len() > self.max {
            self.undo.remove(0);
        }
        self.open = coalesce;
        Ok(())
    }

    /// Ends the current drag: the next command starts a new step.
    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn depth(&self) -> usize {
        self.undo.len()
    }

    pub fn undo(&mut self, p: &mut Project) -> bool {
        self.open = false;
        let Some((inverse, redo)) = self.undo.pop() else {
            return false;
        };
        if inverse.apply(p).is_err() {
            return false; // the track is gone: the step is dropped
        }
        self.redo.push((inverse, redo));
        true
    }

    pub fn redo(&mut self, p: &mut Project) -> bool {
        self.open = false;
        let Some((inverse, redo)) = self.redo.pop() else {
            return false;
        };
        if redo.apply(p).is_err() {
            return false;
        }
        self.undo.push((inverse, redo));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Project {
        let mut p = Project::new("t", "T");
        p.tracks.push(yamaar_model::Track::new(
            7,
            "A",
            yamaar_model::TrackKind::Audio,
        ));
        p
    }

    fn state(p: &Project) -> (f64, f64, bool, bool) {
        let t = p.track(7).unwrap();
        (t.volume, t.pan, t.mute, t.solo)
    }

    #[test]
    fn every_command_round_trips() {
        for c in [
            Command::SetVolume {
                track: 7,
                value: 0.3,
            },
            Command::SetPan {
                track: 7,
                value: -0.8,
            },
            Command::SetMute {
                track: 7,
                value: true,
            },
            Command::SetSolo {
                track: 7,
                value: true,
            },
        ] {
            let mut p = project();
            let before = state(&p);
            let inv = c.apply(&mut p).unwrap();
            assert_ne!(state(&p), before, "{c:?} changed something");
            inv.apply(&mut p).unwrap();
            assert_eq!(state(&p), before, "{c:?} inverted");
        }
    }

    #[test]
    fn bad_commands_leave_the_project_alone() {
        let mut p = project();
        let before = state(&p);
        assert_eq!(
            Command::SetVolume {
                track: 99,
                value: 1.0
            }
            .apply(&mut p),
            Err(EditError::NoSuchTrack(99))
        );
        assert_eq!(
            Command::SetPan {
                track: 7,
                value: f64::NAN
            }
            .apply(&mut p),
            Err(EditError::BadValue)
        );
        assert_eq!(state(&p), before);
    }

    #[test]
    fn a_drag_is_one_undo_step_and_redo_replays_its_end() {
        let mut p = project();
        let mut h = History::default();
        let start = state(&p);
        for v in [0.9, 0.7, 0.5, 0.2] {
            h.apply(&mut p, Command::SetVolume { track: 7, value: v }, true)
                .unwrap();
        }
        assert_eq!(h.depth(), 1);
        h.close();
        h.apply(
            &mut p,
            Command::SetVolume {
                track: 7,
                value: 0.1,
            },
            true,
        )
        .unwrap();
        assert_eq!(h.depth(), 2, "after close a new drag is a new step");
        assert!(h.undo(&mut p));
        assert_eq!(p.track(7).unwrap().volume, 0.2);
        assert!(h.undo(&mut p));
        assert_eq!(state(&p), start, "the whole first drag is undone at once");
        assert!(!h.undo(&mut p));
        assert!(h.redo(&mut p));
        assert_eq!(p.track(7).unwrap().volume, 0.2);
    }

    #[test]
    fn a_different_control_or_no_coalescing_makes_a_new_step() {
        let mut p = project();
        let mut h = History::default();
        h.apply(
            &mut p,
            Command::SetVolume {
                track: 7,
                value: 0.5,
            },
            true,
        )
        .unwrap();
        h.apply(
            &mut p,
            Command::SetPan {
                track: 7,
                value: 0.5,
            },
            true,
        )
        .unwrap();
        h.apply(
            &mut p,
            Command::SetMute {
                track: 7,
                value: true,
            },
            false,
        )
        .unwrap();
        h.apply(
            &mut p,
            Command::SetMute {
                track: 7,
                value: false,
            },
            false,
        )
        .unwrap();
        assert_eq!(h.depth(), 4);
    }

    #[test]
    fn a_new_edit_clears_redo_and_history_is_bounded() {
        let mut p = project();
        let mut h = History::with_limit(5);
        for i in 0..50 {
            h.apply(
                &mut p,
                Command::SetSolo {
                    track: 7,
                    value: i % 2 == 0,
                },
                false,
            )
            .unwrap();
        }
        assert_eq!(h.depth(), 5, "1000 edits would not grow it either");
        assert!(h.undo(&mut p));
        assert!(h.can_redo());
        h.apply(
            &mut p,
            Command::SetMute {
                track: 7,
                value: true,
            },
            false,
        )
        .unwrap();
        assert!(!h.can_redo());
    }

    #[test]
    fn undoing_everything_restores_the_start_after_a_random_run() {
        let mut p = project();
        let start = state(&p);
        let mut h = History::default();
        let mut seed = 12345u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 8
        };
        for _ in 0..40 {
            let r = next();
            let c = match r % 4 {
                0 => Command::SetVolume {
                    track: 7,
                    value: f64::from(next() % 200) / 100.0,
                },
                1 => Command::SetPan {
                    track: 7,
                    value: f64::from(next() % 200) / 100.0 - 1.0,
                },
                2 => Command::SetMute {
                    track: 7,
                    value: next() % 2 == 0,
                },
                _ => Command::SetSolo {
                    track: 7,
                    value: next() % 2 == 0,
                },
            };
            h.apply(&mut p, c, next() % 2 == 0).unwrap();
            if next() % 5 == 0 {
                h.close();
            }
        }
        let end = state(&p);
        while h.undo(&mut p) {}
        assert_eq!(state(&p), start);
        while h.redo(&mut p) {}
        assert_eq!(state(&p), end);
    }
}
