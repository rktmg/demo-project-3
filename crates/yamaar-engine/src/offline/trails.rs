//! Tails that go on. A delay or reverb that is bypassed, switched off or removed while it rings is not cut off: it stays
//! in the signal path as a *trail*, hears nothing new, and what it still holds is added to the signal until it has died
//! away. A trail that never had anything to hold (a project just opened, an export) does nothing at all.

use super::build::hash_of;
use super::*;
use yamaar_model::{Effect, EffectKind, Project};

/// Quiet below this for [`SLEEP_SECONDS`], a trail has nothing left and is not run any more.
const QUIET: f32 = 1e-5;
/// (longer than the longest delay time, so that an echo still on its way is not missed)
const SLEEP_SECONDS: f64 = yamaar_dsp::params::DELAY_MAX_SECONDS + 0.5;
/// Removed effects whose tails are kept at most.
const MOST_GHOSTS: usize = 8;

/// The kinds of built-in effect whose tail is kept, as a name for the kind (0 = none of them).
pub(super) fn family(kind: &EffectKind) -> u64 {
    match kind {
        EffectKind::Delay => 1,
        EffectKind::Reverb => 2,
        _ => 0,
    }
}

/// The running state of a slot that is a trail.
pub(super) struct Trail {
    /// It holds something that may still be heard.
    pub awake: bool,
    quiet: usize,
    dry: (Vec<f32>, Vec<f32>),
}

impl Trail {
    pub fn new() -> Trail {
        Trail {
            awake: false,
            quiet: 0,
            dry: (vec![0.0; CHUNK_FRAMES], vec![0.0; CHUNK_FRAMES]),
        }
    }

    /// Takes on the state of the effect it is given: `from` is the trail that effect was in, if it was one.
    pub fn inherit(&mut self, from: Option<&Trail>) {
        self.awake = from.is_none_or(|t| t.awake);
        self.quiet = from.map_or(0, |t| t.quiet);
    }

    /// Runs `fx` on silence and adds what comes out to `l` and `r`. No allocation.
    pub fn process(
        &mut self,
        fx: &mut dyn yamaar_dsp::Effect,
        params: &[f32],
        ctx: &ProcessContext,
        rate: f64,
        (l, r): (&mut [f32], &mut [f32]),
    ) {
        if !self.awake {
            return;
        }
        let m = l.len().min(CHUNK_FRAMES);
        let (dl, dr) = (&mut self.dry.0[..m], &mut self.dry.1[..m]);
        dl.copy_from_slice(&l[..m]);
        dr.copy_from_slice(&r[..m]);
        l[..m].fill(0.0);
        r[..m].fill(0.0);
        fx.process(&mut l[..m], &mut r[..m], params, ctx, None);
        let loudest = l[..m]
            .iter()
            .chain(&r[..m])
            .fold(0.0f32, |p, x| p.max(x.abs()));
        self.quiet = if loudest < QUIET { self.quiet + m } else { 0 };
        self.awake = (self.quiet as f64) < SLEEP_SECONDS * rate;
        for (x, d) in l.iter_mut().zip(dl.iter()) {
            *x += *d;
        }
        for (x, d) in r.iter_mut().zip(dr.iter()) {
            *x += *d;
        }
    }
}

/// A removed delay or reverb whose tail the next renderers still carry.
#[derive(Clone, Debug)]
pub struct Ghost {
    track_id: i64,
    /// The effects that stood before it.
    after: Vec<i64>,
    effect: Effect,
}

/// Follows the edits of one project and remembers the delays and reverbs that were taken out of it.
#[derive(Default)]
pub struct Trails {
    project: u64,
    present: Vec<Ghost>,
    ghosts: Vec<Ghost>,
}

impl Trails {
    /// To be called with every project a renderer is built from: what to [add](Renderer::add_trails) to that renderer.
    pub fn follow(&mut self, project: &Project) -> Vec<Ghost> {
        let name = hash_of(&project.id);
        if name != self.project {
            *self = Trails {
                project: name,
                ..Default::default()
            };
        }
        let mut now = Vec::new();
        for t in &project.tracks {
            let mut after = Vec::new();
            for e in &t.effects {
                if family(&e.kind) != 0 {
                    now.push(Ghost {
                        track_id: t.id,
                        after: after.clone(),
                        effect: e.clone(),
                    });
                }
                after.push(e.id);
            }
        }
        let still = |g: &Ghost| {
            now.iter()
                .any(|n| n.track_id == g.track_id && n.effect.id == g.effect.id)
        };
        for gone in self.present.iter().filter(|g| !still(g)) {
            self.ghosts.push(gone.clone());
        }
        self.ghosts
            .retain(|g| !still(g) && project.tracks.iter().any(|t| t.id == g.track_id));
        let over = self.ghosts.len().saturating_sub(MOST_GHOSTS);
        self.ghosts.drain(..over);
        self.present = now;
        self.ghosts.clone()
    }
}

impl<'a> Renderer<'a> {
    /// Puts the removed effects in as trails, where they stood. For a renderer that is not running yet (it allocates).
    pub fn add_trails(&mut self, ghosts: &[Ghost]) {
        for g in ghosts {
            let Some(i) = self.strips.iter().position(|s| s.id == g.track_id) else {
                continue;
            };
            let Some(mut f) = make_effect(g.effect.kind.tag()) else {
                continue;
            };
            f.prepare(self.rate);
            let fx = &mut self.strips[i].fx;
            let at = fx
                .iter()
                .rposition(|x| g.after.contains(&x.effect_id))
                .map_or(0, |k| k + 1);
            let params = effect_params(&g.effect).unwrap_or_default();
            let ui_index = fx.get(at).map_or(usize::MAX, |x| x.ui_index);
            fx.insert(at, FxSlot::builtin(&g.effect, f, params, ui_index));
            fx[at].trail = Some(Trail::new());
            fx[at].state_key = hash_of(&(g.effect.kind.tag(), true));
            // the live keyboard's instrument is found by its place
            for v in self.live.iter_mut().filter(|v| v.strip == i) {
                if let Plays::Hosted { slot, .. } = &mut v.plays {
                    if *slot >= at {
                        *slot += 1;
                    }
                }
            }
        }
    }
}
