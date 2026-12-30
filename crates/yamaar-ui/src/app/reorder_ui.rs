//! The question before a move of a plug-in that will be heard. What is warned of comes from
//! [`yamaar_model::reorder`] and from what the host says it knows about the plug-ins that are loaded
//! ([`StudioApp::plugin_traits`]), never from their names.

use super::arr::{Prompt, PromptTarget};
use super::StudioApp;
use yamaar_model::reorder::{judge_move, Reorder, Stage, StageKind};
use yamaar_model::{Effect, EffectKind};

/// The move that waits for the answer: the Mixer Insert's number (or the track's row), the place in the chain and the menu
/// entry (3 up, 4 down).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Move {
    pub insert: Option<i64>,
    pub row: usize,
    pub slot: usize,
    pub id: u32,
}

impl StudioApp {
    /// What moving the effect at `from` of a strip's chain to `to` will sound like. `strip` is the engine's number of it.
    pub fn judge_reorder(&self, strip: i64, chain: &[Effect], from: usize, to: usize) -> Reorder {
        let stages: Vec<Stage> = chain
            .iter()
            .map(|e| Stage {
                active: e.enabled && !e.bypassed,
                kind: match e.kind {
                    EffectKind::Synth => StageKind::Instrument,
                    EffectKind::Plugin if yamaar_model::fx::is_hosted_instrument(e) => {
                        StageKind::Instrument
                    }
                    EffectKind::Plugin => {
                        StageKind::Plugin(self.plugin_traits.get(&(strip, e.id)).copied())
                    }
                    _ => StageKind::BuiltIn,
                },
            })
            .collect();
        judge_move(&stages, from, to)
    }

    /// Asks first where the song plays and the move would be heard. True when the question is open and nothing is to be
    /// done yet.
    pub(super) fn ask_before_move(
        &mut self,
        strip: i64,
        chain: &[Effect],
        (from, to): (usize, usize),
        what: Move,
    ) -> bool {
        if std::mem::take(&mut self.move_confirmed) || !self.studio.header.playing {
            return false;
        }
        let judged = self.judge_reorder(strip, chain, from, to);
        if !judged.needs_warning() {
            return false;
        }
        let [first, second] = judged.explain();
        self.prompt = Some(Prompt {
            title: "Change the order while playing?".into(),
            label: format!("{first}\n{second}\nStop first to make the change unheard."),
            text: String::new(),
            target: PromptTarget::ConfirmReorder(what),
        });
        true
    }

    /// The answer was OK: makes the move, and has the host say when it is what plays.
    pub(super) fn confirmed_move(&mut self, m: Move) {
        self.move_confirmed = true;
        let before = self.manager.as_ref().map(|p| p.revision());
        match m.insert {
            Some(n) => self.insert_fx_action(n, m.slot, m.id),
            None => {
                self.fx_menu_typed(m.row, m.slot, m.id);
            }
        }
        self.move_confirmed = false;
        if self.manager.as_ref().map(|p| p.revision()) != before {
            self.reorder_under_way = true;
            self.studio.status_message = "Changing the plug-in order...".into();
        }
    }

    /// The host: the change that [`reorder_under_way`](Self::reorder_under_way) speaks of is what plays now.
    pub fn reorder_is_in_place(&mut self) {
        if std::mem::take(&mut self.reorder_under_way) {
            self.studio.status_message = "The new plug-in order is playing.".into();
        }
    }
}
