//! Measures how long a hosted plug-in remembers what it was given (see [`yamaar_engine::probe`]), before the second
//! instance of a new order is heard: two more instances, made with the same settings and used for nothing else, are run
//! on a thread of their own. They are offline instances (in a worker each where the backend has workers), so the ones
//! that play are not touched.

use crate::effect::HostedEffect;
use crate::entry::Key;
use crate::entry::PluginEntry;
use crate::registry::PluginRegistry;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use yamaar_engine::probe::{measure, Memory};
use yamaar_engine::{HostBlock, HostedFx};
use yamaar_model::Effect;
use yamaar_plugin_host::state::PluginState;

/// One plug-in to be measured.
pub(crate) struct Request {
    /// The instance that is waiting to be heard: the answer goes to it.
    pub(crate) entry: Weak<PluginEntry>,
    pub(crate) key: Key,
    pub(crate) effect: Effect,
    pub(crate) rate: u32,
    pub(crate) bpm: f64,
    pub(crate) state: PluginState,
}

/// What an answer is kept under: the same plug-in with the same settings remembers as long. The settings, which can be
/// megabytes, by their hash.
#[derive(PartialEq, Eq, Hash, Clone)]
pub(crate) struct Name {
    class: [u8; 16],
    settings: (u64, usize),
    rate: u32,
    bpm: u64,
}

impl Name {
    pub(crate) fn of(r: &Request, bpm: f64) -> Name {
        Name {
            class: r.state.class_id,
            settings: {
                let mut h = DefaultHasher::new();
                (&r.state.component, &r.state.controller).hash(&mut h);
                (h.finish(), r.state.component.len())
            },
            rate: r.rate,
            bpm: bpm.to_bits(),
        }
    }
}

fn feed<'a>(fx: &'a mut HostedEffect, bpm: f64) -> impl FnMut(&mut [f32], &mut [f32], i64) + 'a {
    move |l, r, position| {
        let block = HostBlock {
            position,
            playing: true,
            bpm,
            beat: None,
            events: &[],
            params: &[],
            key: None,
        };
        fx.process_hosted(l, r, &block);
    }
}

/// `None` when there is no answer: an instance could not be made or did not work, or `stop` was set. (An instance that
/// stops working passes its input on, which would read as "remembers nothing".)
pub(crate) fn run(
    reg: &Arc<PluginRegistry>,
    r: &Request,
    bpm: f64,
    stop: &Arc<AtomicBool>,
) -> Option<Memory> {
    let instance = || reg.probe_instance(r.key, &r.effect, r.rate, r.state.clone(), stop);
    let (a, b) = (instance()?, instance()?);
    let healthy = |e: &PluginEntry| {
        !e.is_faulted()
            && e.status.errors.load(Ordering::Relaxed) == 0
            && e.status.busy_skips.load(Ordering::Relaxed) == 0
            && e.with_control(|p| p.lost()).flatten().is_none()
    };
    let (mut fa, mut fb) = (
        HostedEffect::new(Arc::clone(&a)),
        HostedEffect::new(Arc::clone(&b)),
    );
    let found = measure(
        f64::from(r.rate),
        feed(&mut fa, bpm),
        feed(&mut fb, bpm),
        || stop.load(Ordering::Relaxed) || !healthy(&a) || !healthy(&b),
    )?;
    (healthy(&a) && healthy(&b)).then_some(found)
}
