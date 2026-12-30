//! What a held drag protects: editing shortcuts wait while it holds clips, notes or a control being turned, and a drag
//! whose release never arrived is ended by the next press.

use super::*;

impl StudioApp {
    /// Whether the held drag points into clips, notes, steps, points or rows by their place in a list, or is one undo
    /// step still being made of them: an edit underneath it would make it write the wrong thing.
    fn drag_holds_content(&self) -> bool {
        use arr::ArrDrag as A;
        use audio_edit::AudioSelDrag as S;
        use insert_strips::InsertDrag as I;
        use piano_edit::PianoDrag as P;
        matches!(
            self.drag,
            Some(
                Drag::Arr(
                    A::Move { .. }
                        | A::ResizeR { .. }
                        | A::ResizeL { .. }
                        | A::Stretch { .. }
                        | A::Auto { .. }
                ) | Drag::Piano(
                    P::Size { .. }
                        | P::Move { .. }
                        | P::ResizeR { .. }
                        | P::ResizeL { .. }
                        | P::Ctl { .. }
                        | P::Erase
                ) | Drag::AudioSel(S::Fade(_) | S::Marker(_) | S::Slider(..))
                    | Drag::RackPaint(..)
                    | Drag::RackVel(..)
                    | Drag::RackKnob(..)
                    | Drag::Fader(..)
                    | Drag::Pan(..)
                    | Drag::SendLevel(..)
                    | Drag::FxKnob(..)
                    | Drag::EqNode(..)
                    | Drag::InsertFx(_)
                    | Drag::HostedParam(..)
                    | Drag::HeaderEdge(..)
                    | Drag::Marker { .. }
                    | Drag::Tempo { .. }
                    | Drag::Strip(_)
                    | Drag::Insert(I::Fader(..) | I::Pan(..) | I::Selector(..))
            )
        )
    }

    /// Asked before anything edits the project from a key or a menu (also Undo / Redo). True: refuse it, a drag holds
    /// the content. Otherwise a tempo / time-signature drag still open is closed into its own step and ended first, so
    /// the edit cannot join it and later movements, with the button still down, change nothing.
    pub(super) fn edit_blocked(&mut self) -> bool {
        if self.drag_holds_content() {
            return true;
        }
        if matches!(
            self.drag,
            Some(Drag::HeaderBpm { moved: true, .. } | Drag::HeaderSig { moved: true, .. })
        ) {
            self.close_header_gesture();
            self.drag = None;
        }
        false
    }

    /// A new press means an earlier drag's release was lost: that drag ends now, as if the button had gone up.
    pub fn release_abandoned_drag(&mut self) {
        match self.drag {
            Some(Drag::HeaderBpm { moved, .. } | Drag::HeaderSig { moved, .. }) => {
                self.drag = None;
                if moved {
                    self.close_header_gesture();
                }
                // a press that never moved is dropped: nothing was changed, and no text box opens now
            }
            _ if self.drag_holds_content() => self.mouse_up_at(None),
            _ => {}
        }
    }

    /// Whether the held drag changes one value or cell a movement at a time: its undo step is recorded at the first
    /// change, so the release has to take the later movements into it ([`Self::finish_value_drag`]).
    pub(super) fn drag_sets_values(&self) -> bool {
        matches!(
            self.drag,
            Some(
                Drag::RackPaint(..)
                    | Drag::RackVel(..)
                    | Drag::RackKnob(..)
                    | Drag::Fader(..)
                    | Drag::Pan(..)
                    | Drag::SendLevel(..)
                    | Drag::FxKnob(..)
                    | Drag::EqNode(..)
                    | Drag::InsertFx(_)
                    | Drag::Insert(_)
            )
        )
    }

    /// A value drag's step was recorded at its first change: the later movements are part of it.
    pub(super) fn finish_value_drag(&mut self) {
        self.sync_to_model();
        if let Some(m) = self.manager.as_mut() {
            m.absorb_continuation();
        }
        self.refresh_history_flags();
    }
}

#[cfg(test)]
mod tests {
    use super::arr::ArrDrag as A;
    use super::audio_edit::AudioSelDrag as S;
    use super::piano_edit::PianoDrag as P;
    use super::*;

    fn with(d: Drag) -> StudioApp {
        let mut a = StudioApp::new();
        a.drag = Some(d);
        a
    }

    #[test]
    fn every_drag_that_holds_content_refuses_edits_and_ends_at_the_next_press() {
        let held = [
            Drag::Arr(A::Move {
                anchor: 0,
                grab: 0.0,
                origs: Vec::new(),
                row0: 0,
                moved: false,
            }),
            Drag::Arr(A::ResizeR { i: 0 }),
            Drag::Arr(A::ResizeL {
                i: 0,
                start0: 0.0,
                len0: 1.0,
                trim0: 0.0,
                notes0: Vec::new(),
            }),
            Drag::Arr(A::Stretch {
                ids: Vec::new(),
                len0: Vec::new(),
                anchor: 0,
                factor: 1.0,
            }),
            Drag::Arr(A::Auto { row: 0, idx: 0 }),
            Drag::Piano(P::Size {
                orig: Vec::new(),
                lead: 0,
            }),
            Drag::Piano(P::Move {
                orig: Vec::new(),
                lead: 0,
                grab: 0.0,
            }),
            Drag::Piano(P::ResizeR {
                orig: Vec::new(),
                lead: 0,
            }),
            Drag::Piano(P::ResizeL {
                orig: Vec::new(),
                lead: 0,
            }),
            Drag::Piano(P::Ctl { id: 1 }),
            Drag::Piano(P::Erase),
            Drag::AudioSel(S::Fade(true)),
            Drag::AudioSel(S::Marker(0)),
            Drag::RackPaint(1, true),
            Drag::RackKnob(0, false, 0.0, 0.0, 0.5),
        ];
        for d in held {
            let mut a = with(d);
            assert!(a.edit_blocked());
            assert!(!a.undo() && !a.redo());
            assert!(a.drag.is_some(), "the drag is kept");
            a.release_abandoned_drag();
            assert!(a.drag.is_none());
            assert!(!a.edit_blocked(), "edits work again");
        }
    }

    #[test]
    fn every_held_mixer_and_effect_control_refuses_edits_and_ends_at_the_next_press() {
        use super::insert_strips::InsertDrag as I;
        let r = yamaar_gfx::Rect::new(0.0, 0.0, 10.0, 100.0);
        for d in [
            Drag::Fader(0, r),
            Drag::Pan(0, 0.0, 0.0, 0.0),
            Drag::SendLevel(0, 0, r),
            Drag::FxKnob(0, 0, 0, 0.0, 0.0, 0.5),
            Drag::EqNode(0, 0, 0, r),
            Drag::InsertFx(insert_fx::InsertFxDrag::EqNode(1, 0, 0, r)),
            Drag::HostedParam(0, 0, 0, r),
            Drag::HeaderEdge(0, 72.0, 0.0),
            Drag::Insert(I::Fader(1, r)),
            Drag::Insert(I::Pan(1, 0.0, 0.0, 0.0)),
        ] {
            let mut a = with(d);
            assert!(a.edit_blocked());
            assert!(!a.undo() && !a.redo());
            assert!(a.drag.is_some(), "the drag is kept");
            a.release_abandoned_drag();
            assert!(a.drag.is_none());
        }
        // the strip row's scroll bar changes no project data
        assert!(!with(Drag::Insert(I::Scroll(0.0))).edit_blocked());
    }

    #[test]
    fn a_drag_that_holds_no_content_refuses_nothing() {
        for d in [
            Drag::Arr(A::Lasso),
            Drag::Piano(P::Keys),
            Drag::AudioSel(S::Select(0.0)),
            Drag::RulerScrub,
        ] {
            let mut a = with(d);
            assert!(!a.edit_blocked());
            a.release_abandoned_drag();
            assert!(a.drag.is_some(), "left alone");
        }
    }
}
