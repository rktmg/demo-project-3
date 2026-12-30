//! `SetStep` / `SetChannel` sent over the frames of one gesture: they write no clip, so the history stays sparse, and it
//! restores exactly what a history of whole-project deltas restores. AUTOMATED headless tests.

use yamaar_edit::manager::{ProjectCommand as C, ProjectManager};
use yamaar_model::ids::{ChannelId, PatternId};
use yamaar_model::rack::{self, ChannelParams};
use yamaar_model::{Clip, Project, Track, TrackKind};

fn project() -> Project {
    let mut p = Project::new("rc", "RackContinuation");
    p.tracks = vec![
        Track::new(1, "A", TrackKind::Audio),
        Track::new(2, "Master", TrackKind::Master),
    ];
    for i in 0..20 {
        p.clips
            .push(Clip::new_audio(10 + i, 1, "", i as f64 * 4.0, 4.0));
    }
    rack::add_pattern(&mut p).expect("a pattern");
    for name in ["Kick", "Snare"] {
        rack::add_channel(&mut p, name, "kick", 0xff00ff00, None).expect("a channel");
    }
    p
}

fn ids(p: &Project) -> (PatternId, Vec<ChannelId>) {
    let r = rack::Rack::read(&p.raw).expect("a rack");
    (r.patterns[0].id, r.channels.iter().map(|c| c.id).collect())
}

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

fn command(rng: &mut Rng, p: &Project) -> C {
    let (pattern, channels) = ids(p);
    let channel = channels[rng.below(channels.len() as u64) as usize];
    if rng.below(2) == 0 {
        C::SetStep {
            pattern,
            channel,
            step: rng.below(16) as usize,
            state: Some((1 + rng.below(127) as i64, rng.below(2) == 0)),
        }
    } else {
        C::SetChannel {
            channel,
            params: ChannelParams {
                volume: rng.below(125) as f64 / 100.0,
                pan: rng.below(200) as f64 / 100.0 - 1.0,
                mute: rng.below(2) == 0,
                solo: rng.below(2) == 0,
            },
        }
    }
}

/// One gesture as the app sends it: the step is recorded at the first change, later frames are dropped into it.
fn gesture(m: &mut ProjectManager, cmds: &[C]) -> bool {
    let mut recorded = false;
    for c in cmds {
        m.begin_step();
        m.apply_in_gesture(c.clone()).expect("applies");
        if recorded {
            m.drop_step();
        } else {
            recorded = m.end_step();
        }
    }
    if recorded {
        m.absorb_continuation();
    }
    recorded
}

#[test]
fn random_gestures_match_a_history_of_whole_deltas() {
    for seed in 1..=60u64 {
        let base = project();
        let mut sparse = ProjectManager::new(base.clone());
        let mut whole = ProjectManager::new(base.clone());
        // a foreign change over a sparse step makes `whole` keep whole-project deltas from here on
        for m in [&mut sparse, &mut whole] {
            m.begin_step();
            m.apply_in_gesture(command(&mut Rng(99), &base))
                .expect("applies");
            m.end_step();
        }
        let same = whole.project().clone();
        whole.replace(same);
        let mut rng = Rng(seed);
        let mut states = vec![sparse.project().clone()];
        for _ in 0..8 {
            let cmds: Vec<C> = (0..1 + rng.below(6))
                .map(|_| command(&mut rng, &base))
                .collect();
            let a = gesture(&mut sparse, &cmds);
            let b = gesture(&mut whole, &cmds);
            assert_eq!(a, b, "seed {seed}");
            assert!(sparse.project() == whole.project(), "seed {seed}");
            if a {
                states.push(sparse.project().clone());
            }
        }
        assert_eq!(sparse.history_form(), (0, 0), "seed {seed}");
        assert!(whole.history_form().1 > 0, "seed {seed}: the comparison");
        for s in states.iter().rev().skip(1) {
            assert!(sparse.undo() && whole.undo(), "seed {seed}");
            assert!(sparse.project() == s, "seed {seed}: undo");
            assert!(whole.project() == s, "seed {seed}: undo, whole");
        }
        for s in states.iter().skip(1) {
            assert!(sparse.redo() && whole.redo(), "seed {seed}");
            assert!(sparse.project() == s, "seed {seed}: redo");
            assert!(whole.project() == s, "seed {seed}: redo, whole");
        }
    }
}

#[test]
fn a_refused_step_or_channel_leaves_nothing() {
    let base = project();
    let (pattern, channels) = ids(&base);
    let mut m = ProjectManager::new(base.clone());
    let refused = [
        C::SetStep {
            pattern,
            channel: channels[0],
            step: 999,
            state: Some((90, true)),
        },
        C::SetStep {
            pattern,
            channel: ChannelId::new(999),
            step: 0,
            state: Some((90, true)),
        },
        C::SetChannel {
            channel: ChannelId::new(999),
            params: ChannelParams {
                volume: 1.0,
                pan: 0.0,
                mute: false,
                solo: false,
            },
        },
    ];
    for c in refused {
        m.begin_step();
        assert!(m.apply_in_gesture(c).is_err());
        assert!(!m.end_step());
        assert!(*m.project() == base);
    }
    assert_eq!((m.depth(), m.history_form()), (0, (0, 0)));
    assert!(!m.is_modified());
}

#[test]
fn a_save_during_a_gesture_is_not_what_the_step_leads_to() {
    let base = project();
    let mut rng = Rng(7);
    let mut m = ProjectManager::new(base.clone());
    let (pattern, channels) = ids(&base);
    let step = |k| C::SetStep {
        pattern,
        channel: channels[0],
        step: k,
        state: Some((1 + rng.below(1) as i64 + 89, true)),
    };
    let cmds: Vec<C> = (0..3).map(step).collect();
    m.begin_step();
    m.apply_in_gesture(cmds[0].clone()).unwrap();
    assert!(m.end_step());
    m.mark_saved();
    m.begin_step();
    m.apply_in_gesture(cmds[1].clone()).unwrap();
    m.drop_step();
    assert!(m.is_modified());
    m.absorb_continuation();
    assert!(m.is_modified(), "the save was in the middle of the step");
    assert!(m.undo());
    assert!(*m.project() == base);
    assert!(m.is_modified());
    assert!(m.redo());
    assert!(m.is_modified());
}
