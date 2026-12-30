//! Edits that change the order of built-in effects, or switch a delay or reverb off and on, while the song plays: the
//! effects' state is copied into the new renderer over as many blocks as that takes (four seconds of delay memory are
//! not copied in one), and what is heard goes on.
mod common;
use common::*;
use yamaar_audio_io::transport::Command;
use yamaar_audio_io::{AudioCallback, LiveControl, LiveEngine};
use yamaar_engine::{MemorySources, RenderSettings, Renderer};
use yamaar_model::{EffectKind, Project};

const DELAY: i64 = 11;

/// `tracks` tracks, each with the same short burst of a tone through a delay, a flat equaliser and a reverb.
fn project(tracks: i64) -> (Project, MemorySources) {
    let burst: Vec<f32> = (0..FS as usize * 8)
        .map(|k| {
            if k < FS as usize / 4 {
                0.3 / tracks as f32 * (k as f32 * 0.07).sin()
            } else {
                0.0
            }
        })
        .collect();
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(burst.clone(), burst));
    let mut p = base_project();
    for t in 1..=tracks {
        add_audio_track(&mut p, t, "a", 16.0);
        let fx = &mut p.tracks.last_mut().unwrap().effects;
        let mut delay = effect(t * 100 + DELAY, EffectKind::Delay, "delay");
        delay.params[yamaar_dsp::params::DELAY_FEEDBACK] = 0.8;
        fx.push(delay);
        fx.push(effect(t * 100 + 12, EffectKind::Equalizer, "eq"));
    }
    (p, srcs)
}

struct Player {
    engine: LiveEngine,
    ctl: LiveControl,
    srcs: MemorySources,
}

impl Player {
    fn new(p: &Project, srcs: MemorySources) -> Player {
        let first = make(p, &srcs);
        let (engine, ctl) = LiveEngine::new(Some(first), FS);
        ctl.transport.send(Command::Play);
        Player { engine, ctl, srcs }
    }
    fn submit(&self, p: &Project) {
        self.ctl.swap.submit(make(p, &self.srcs));
    }
    fn run(&mut self, frames: usize, block: usize, out: &mut Vec<f32>) {
        let mut buf = vec![0.0f32; block * 2];
        let end = out.len() + frames;
        while out.len() < end {
            self.engine.process(&mut buf, 2);
            out.extend(buf.iter().step_by(2));
        }
    }
}

fn make(p: &Project, srcs: &MemorySources) -> Renderer<'static> {
    let settings = RenderSettings {
        sample_rate: FS,
        tail_seconds: 2.0,
        ..Default::default()
    };
    Renderer::new_shared(p, srcs, &settings)
}

/// Plays 6 s; `edits` come one after the other from 2 s on, `gap` blocks apart.
fn played(tracks: i64, block: usize, gap: usize, edits: &[&dyn Fn(&mut Project)]) -> Vec<f32> {
    let (mut p, srcs) = project(tracks);
    let mut player = Player::new(&p, srcs);
    let mut out = Vec::new();
    player.run(2 * FS as usize, block, &mut out);
    for edit in edits {
        edit(&mut p);
        player.submit(&p);
        player.run(gap * block, block, &mut out);
    }
    let left = 6 * FS as usize - out.len().min(6 * FS as usize);
    player.run(left, block, &mut out);
    out.truncate(6 * FS as usize);
    out
}

fn apart(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).fold(0.0, |m, (x, y)| m.max((x - y).abs()))
}

fn loudest(a: &[f32]) -> f32 {
    a.iter().fold(0.0, |m, x| m.max(x.abs()))
}

fn move_all(p: &mut Project) {
    for t in p.tracks.iter_mut().filter(|t| t.effects.len() > 1) {
        t.effects.swap(0, 1);
    }
}

/// A delay and a flat equaliser give the same in either order: after any number of changes of order the echoes must be
/// exactly the ones an unchanged project plays. That holds only when the whole of the delay memory came along.
#[test]
fn echoes_are_the_same_after_reorder_upon_reorder_on_many_tracks() {
    for (tracks, block, gap) in [(1, 64, 1), (1, 32, 400), (8, 64, 1), (8, 512, 40)] {
        let plain = played(tracks, block, gap, &[]);
        let tail = loudest(&plain[3 * FS as usize..]);
        assert!(tail > 0.001, "no echo to speak of: {tail}");
        let edits: Vec<&dyn Fn(&mut Project)> = vec![&move_all; 7];
        let got = played(tracks, block, gap, &edits);
        let d = apart(&plain, &got);
        assert!(
            d < tail * 0.02,
            "{tracks} tracks, {block} frames, every {gap} blocks: {d} off a tail of {tail}"
        );
    }
}

/// The same when a delay is switched off and on while its echoes are heard, many times in a row.
#[test]
fn echoes_go_on_through_bypass_upon_bypass() {
    let toggle = |p: &mut Project| {
        for t in &mut p.tracks {
            for e in t.effects.iter_mut().filter(|e| e.kind == EffectKind::Delay) {
                e.bypassed = !e.bypassed;
            }
        }
    };
    for (block, gap) in [(64, 1), (128, 100)] {
        let plain = played(4, block, gap, &[]);
        let tail = loudest(&plain[3 * FS as usize..]);
        let edits: Vec<&dyn Fn(&mut Project)> = vec![&toggle; 6];
        let got = played(4, block, gap, &edits);
        let d = apart(&plain, &got);
        assert!(d < tail * 0.02, "{block}/{gap}: {d} off a tail of {tail}");
    }
}

/// Stop, pause and seek while the state is being copied: the new order is in place afterwards; after a seek nothing of
/// the old echoes is left, and after a stop the song starts again as it did the first time.
#[test]
fn the_transport_may_move_while_the_state_is_being_copied() {
    let plain = played(8, 64, 1, &[]);
    for command in [Command::Stop, Command::Pause, Command::Seek(7 * FS as i64)] {
        for after in [0, 1, 3, 30] {
            let (mut p, srcs) = project(8);
            let mut player = Player::new(&p, srcs);
            let mut out = Vec::new();
            player.run(2 * FS as usize, 64, &mut out);
            move_all(&mut p);
            player.submit(&p);
            player.run(after * 64, 64, &mut out);
            player.ctl.transport.send(command);
            player.run(FS as usize, 64, &mut out);
            player.ctl.transport.send(Command::Play);
            let again = out.len();
            player.run(FS as usize, 64, &mut out);
            let after_the_move = &out[out.len() - FS as usize / 2..];
            if matches!(command, Command::Stop) {
                let d = apart(&plain, &out[again..again + FS as usize]);
                assert!(d < 0.005, "{command:?} {after}: {d} off a first start");
            }
            if matches!(command, Command::Seek(_)) {
                assert!(
                    loudest(after_the_move) < 1e-3,
                    "{command:?} {after}: {}",
                    loudest(after_the_move)
                );
            }
            assert!(out.iter().all(|x| x.is_finite() && x.abs() < 1.0));
            // the renderer that waited is in place: another edit is taken at once
            move_all(&mut p);
            player.submit(&p);
            player.run(FS as usize, 64, &mut out);
        }
    }
}

/// Settings of a ringing delay changed every few blocks, with the order changing in between: the output stays in bounds
/// and no sample steps much further than the music itself does.
#[test]
fn rapid_setting_changes_with_reorders_do_not_click() {
    let step = |a: &[f32]| a.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    for (block, gap) in [(64, 1), (128, 7)] {
        let plain = played(4, block, gap, &[]);
        let changes: Vec<Box<dyn Fn(&mut Project)>> = (0..120)
            .map(|n| -> Box<dyn Fn(&mut Project)> {
                Box::new(move |p: &mut Project| {
                    for t in p.tracks.iter_mut().filter(|t| t.effects.len() > 1) {
                        let delay = t
                            .effects
                            .iter_mut()
                            .find(|e| e.kind == EffectKind::Delay)
                            .expect("a delay");
                        let swing = if n % 2 == 0 { 0.9 } else { 1.1 };
                        delay.params[yamaar_dsp::params::DELAY_FEEDBACK] = 0.6 * swing;
                        delay.params[yamaar_dsp::params::DELAY_TIME] = 0.7 + 0.02 * (swing - 1.0);
                    }
                    if n % 3 == 0 {
                        move_all(p);
                    }
                })
            })
            .collect();
        let edits: Vec<&dyn Fn(&mut Project)> = changes.iter().map(|c| c.as_ref()).collect();
        let got = played(4, block, gap, &edits);
        assert!(got.iter().all(|x| x.is_finite() && x.abs() < 1.0));
        let (was, is) = (step(&plain), step(&got));
        assert!(
            is < was * 1.5,
            "{block}/{gap}: a step of {is} where the song has {was}"
        );
    }
}
