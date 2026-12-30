//! The other way for two renderers to be heard side by side while one fades into the other. Built-in effects that both
//! have are normally *shared*: one running effect, in its place in both (see [`Renderer::mark_shared`]). That cannot be
//! where an edit changed their order. Then this renderer gets effects of its own, each in the running state of the old
//! one's: the state is copied over, in parts, while the old renderer goes on playing, and brought up to date in the block
//! in which the two change over. A hosted plug-in is one running thing and cannot be copied; it stays shared, and where
//! two of *them* changed places there is no side by side at all.

use super::*;

/// The built-in effect of `old` whose state the slot `a` of the strip `id` can take over.
fn source<'s, 'a>(old: &'s Renderer<'a>, id: i64, a: &FxSlot) -> Option<&'s FxSlot> {
    let strip = old.strips.iter().find(|o| o.id == id)?;
    strip.fx.iter().find(|b| {
        b.effect_id == a.effect_id
            && (b.state_key == a.state_key || a.family != 0 && b.family == a.family)
            && matches!(b.proc, Proc::Builtin(_))
    })
}

/// Whether the effects the two strips both have stand in the same order, and are on or off alike.
fn same_chain(n: &Strip, o: &Strip) -> bool {
    let mut from = 0;
    n.fx.iter().all(
        |a| match o.fx.iter().position(|b| b.effect_id == a.effect_id) {
            Some(k) if k >= from && o.fx[k].state_key == a.state_key => {
                from = k + 1;
                true
            }
            Some(_) => false,
            None => true,
        },
    )
}

impl<'a> Renderer<'a> {
    /// Where [`can_share_with`](Self::can_share_with) says no: whether the two can be heard side by side if this renderer
    /// copies the state of built-in effects instead, of the tracks whose chain changed, or if that is not enough, of all.
    /// Allocates nothing. On `true`, copy with [`fork_step`](Self::fork_step) until it says it is done, and only then let
    /// this renderer take over from `old` (which brings the copies up to date). On `false` nothing is changed.
    pub fn fork_from(&mut self, old: &mut Renderer<'a>) -> bool {
        if self.project_key != old.project_key || self.rate != old.rate {
            return false;
        }
        for n in self.strips.iter_mut() {
            n.copies = old
                .strips
                .iter()
                .find(|o| o.id == n.id)
                .is_some_and(|o| !same_chain(n, o));
        }
        self.mark_shared(old);
        if !self.can_share_with(old) {
            // (which strip feeds which has changed, so the effects of unchanged chains would have to run in two orders)
            for n in self.strips.iter_mut() {
                n.copies = true;
            }
            self.mark_shared(old);
            if !self.can_share_with(old) {
                self.fork_cancel();
                return false;
            }
        }
        self.fork_restart(old);
        true
    }

    /// Whether a delay or reverb was switched off or on again: its state has to be copied to the other kind of slot.
    pub fn needs_fork(&self, old: &Renderer<'a>) -> bool {
        self.project_key == old.project_key
            && self.rate == old.rate
            && self.strips.iter().any(|n| {
                n.fx.iter().any(|a| {
                    a.family != 0
                        && source(old, n.id, a).is_some_and(|b| b.state_key != a.state_key)
                })
            })
    }

    /// Starts the copying over: what has been copied no longer holds (the old renderer's effects were reset).
    pub fn fork_restart(&mut self, old: &Renderer<'a>) {
        for n in self.strips.iter_mut().filter(|n| n.copies) {
            for a in n.fx.iter_mut() {
                let Some(b) = source(old, n.id, a) else {
                    continue;
                };
                if let (Proc::Builtin(new), Proc::Builtin(was)) = (&mut a.proc, &b.proc) {
                    new.fork_begin(was.as_ref());
                }
            }
        }
    }

    /// Copies the next part, at most about `frames` frames of effect memory. True when the large buffers are all copied
    /// and up to date to within a little. No allocation.
    pub fn fork_step(&mut self, old: &Renderer<'a>, frames: usize) -> bool {
        let mut budget = frames;
        let mut all = true;
        for n in self.strips.iter_mut().filter(|n| n.copies) {
            for a in n.fx.iter_mut() {
                let Some(b) = source(old, n.id, a) else {
                    continue;
                };
                if let (Proc::Builtin(new), Proc::Builtin(was)) = (&mut a.proc, &b.proc) {
                    // (an effect that is done keeps up with the old one here, which costs next to nothing)
                    all &= new.fork_step(was.as_ref(), &mut budget);
                }
            }
        }
        all
    }

    /// Gives up the copies: this renderer takes over `old`'s effects themselves (when nothing of `old` is heard any more).
    pub fn fork_cancel(&mut self) {
        for n in self.strips.iter_mut() {
            n.copies = false;
        }
    }

    /// The last part of the copying, in the block in which the two change over (part of
    /// [`adopt_live`](Self::adopt_live)).
    pub(super) fn fork_finish(&mut self, old: &Renderer<'a>) {
        for n in self.strips.iter_mut().filter(|n| n.copies) {
            for a in n.fx.iter_mut() {
                let Some(b) = source(old, n.id, a) else {
                    continue;
                };
                if let (Proc::Builtin(new), Proc::Builtin(was)) = (&mut a.proc, &b.proc) {
                    new.fork_finish(was.as_ref());
                    if let Some(t) = a.trail.as_mut() {
                        t.inherit(b.trail.as_ref());
                    }
                    // (from the values it had, it glides to the new ones)
                    if a.params.len() == b.params.len() {
                        a.params.copy_from_slice(&b.params);
                    }
                }
            }
        }
    }
}
