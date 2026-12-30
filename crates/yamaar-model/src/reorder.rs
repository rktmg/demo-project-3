//! What a change of the order of a chain will sound like while it plays. Pure: the audio side supplies what it knows about
//! each plug-in, the interface asks before the move is made.
//!
//! Built-in effects have their state copied and the two orders are crossfaded. A hosted plug-in's state cannot be read or
//! run in two orders, so where the order around one changes, second instances with the same settings are made and run
//! beside the old ones, unheard, for a few seconds before the two orders are crossfaded.

/// What the host knows about a hosted plug-in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PluginTraits {
    /// Frames the plug-in says it rings on after its input stops. 0 = none reported, which many plug-ins with a memory say.
    pub tail_frames: u32,
}

/// One place in a chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stage {
    /// Switched on and not bypassed: only such a stage is in the signal.
    pub active: bool,
    pub kind: StageKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageKind {
    BuiltIn,
    Instrument,
    /// A hosted effect; `None` when it is not loaded or the host knows nothing about it.
    Plugin(Option<PluginTraits>),
}

/// From the gentlest to the most disruptive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reorder {
    /// Nothing that is in the signal changes its place.
    Unchanged,
    /// The engine copies what it can and crossfades: no step, though the tone changes as the new order asks.
    Crossfaded,
    /// Second instances of the plug-ins are warmed before the crossfade: heard a few seconds later, without a jump. What
    /// a plug-in keeps that is not among its settings, or that lasts longer than the warm-up, starts anew.
    Prepared,
    /// As `Prepared`, but a plug-in reports a tail longer than the longest warm-up.
    TailMayChange,
    /// Nothing is known about a plug-in (it is not loaded): no second instance can be counted on.
    Unknown,
    /// The move is not possible (an instrument stays first).
    Unsupported,
}

impl Reorder {
    /// Whether the user should be asked before the move is made while the song plays.
    pub fn needs_warning(self) -> bool {
        matches!(
            self,
            Reorder::Prepared | Reorder::TailMayChange | Reorder::Unknown
        )
    }

    /// Two short lines for the question (empty where none is asked).
    pub fn explain(self) -> [&'static str; 2] {
        match self {
            Reorder::Prepared => [
                "The new order is prepared beside the old one",
                "and is heard as soon as it is ready.",
            ],
            Reorder::TailMayChange => [
                "A plug-in reports a very long tail: the new order",
                "is heard after a while, with a shorter tail.",
            ],
            Reorder::Unknown => [
                "A plug-in is not loaded, so nothing is known:",
                "the change may be heard.",
            ],
            _ => ["", ""],
        }
    }
}

/// Tail, in frames at 48 kHz, beyond which a warm-up cannot be promised to have built it up (10 s).
const LONG_TAIL_FRAMES: u32 = 480_000;

/// What moving the stage at `from` to `to` will do.
pub fn judge_move(chain: &[Stage], from: usize, to: usize) -> Reorder {
    if from >= chain.len() || to >= chain.len() || from == to {
        return Reorder::Unchanged;
    }
    let moved = chain[from];
    let passed = if from < to {
        &chain[from + 1..=to]
    } else {
        &chain[to..from]
    };
    if moved.kind == StageKind::Instrument || passed.iter().any(|s| s.kind == StageKind::Instrument)
    {
        return Reorder::Unsupported;
    }
    if !moved.active {
        return Reorder::Unchanged;
    }
    passed
        .iter()
        .filter(|s| s.active)
        .map(|s| {
            let plugins = [moved.kind, s.kind].map(|k| match k {
                StageKind::Plugin(t) => Some(t),
                _ => None,
            });
            if plugins.iter().all(Option::is_none) {
                Reorder::Crossfaded
            } else if plugins.contains(&Some(None)) {
                Reorder::Unknown
            } else if plugins.iter().any(|p| {
                p.flatten()
                    .is_some_and(|t| t.tail_frames > LONG_TAIL_FRAMES)
            }) {
                Reorder::TailMayChange
            } else {
                Reorder::Prepared
            }
        })
        .max()
        .unwrap_or(Reorder::Unchanged)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(kind: StageKind) -> Stage {
        Stage { active: true, kind }
    }

    fn plugin(tail_frames: u32) -> Stage {
        on(StageKind::Plugin(Some(PluginTraits { tail_frames })))
    }

    #[test]
    fn built_in_effects_are_crossfaded() {
        let chain = [on(StageKind::BuiltIn), on(StageKind::BuiltIn), plugin(100)];
        assert_eq!(judge_move(&chain, 0, 1), Reorder::Crossfaded);
        assert!(!judge_move(&chain, 0, 1).needs_warning());
    }

    #[test]
    fn a_change_of_order_around_a_plug_in_is_prepared() {
        assert_eq!(judge_move(&[plugin(0), plugin(0)], 0, 1), Reorder::Prepared);
        let chain = [on(StageKind::BuiltIn), plugin(100)];
        assert_eq!(judge_move(&chain, 1, 0), Reorder::Prepared);
        assert_eq!(
            judge_move(&[plugin(0), plugin(960_000)], 1, 0),
            Reorder::TailMayChange
        );
        let unloaded = on(StageKind::Plugin(None));
        assert_eq!(judge_move(&[unloaded, plugin(0)], 0, 1), Reorder::Unknown);
    }

    #[test]
    fn what_is_not_in_the_signal_moves_without_a_sound() {
        let off = Stage {
            active: false,
            ..plugin(480)
        };
        assert_eq!(judge_move(&[off, plugin(0)], 0, 1), Reorder::Unchanged);
        assert_eq!(judge_move(&[off, plugin(0)], 1, 0), Reorder::Unchanged);
        assert_eq!(judge_move(&[plugin(0)], 0, 5), Reorder::Unchanged);
    }

    #[test]
    fn an_instrument_stays_where_it_is() {
        let chain = [on(StageKind::Instrument), plugin(0)];
        assert_eq!(judge_move(&chain, 1, 0), Reorder::Unsupported);
        assert_eq!(judge_move(&chain, 0, 1), Reorder::Unsupported);
        assert!(!Reorder::Unsupported.needs_warning());
    }
}
