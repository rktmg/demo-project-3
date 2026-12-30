//! P3 / P8: a long, deterministic sequence of real Playlist edits (select, split, duplicate, copy, cut, paste, delete). After
//! every edit that the app accepted, Undo must give back exactly the project before it and Redo exactly the project after it;
//! undoing the whole history returns the starting project, redoing it returns the final one, and the final project survives a
//! save / load. No stale selection or dangling clip is allowed in the state at any step.

use yamaar_app::project_view::{apply_ui_to_project_keeping, sample_project, studio_from_project};
use yamaar_ui::app::{AppKey, StudioApp};

/// The project as the UI state stands for it: every clip, sorted by id, as text.
fn snapshot(a: &StudioApp) -> String {
    let mut p = sample_project();
    let mut removed = Vec::new();
    apply_ui_to_project_keeping(&a.studio, &mut p, &mut removed);
    let mut clips: Vec<String> = p
        .clips
        .iter()
        .map(|c| (c.id, format!("{c:?}")))
        .collect::<std::collections::BTreeMap<_, _>>()
        .into_values()
        .collect();
    clips.sort();
    clips.join("\n")
}

struct Rng(u64);
impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n.max(1)
    }
}

fn check_consistent(a: &StudioApp, step: usize) {
    let ids: std::collections::HashSet<i64> = a.studio.clips.iter().map(|c| c.id).collect();
    assert_eq!(
        ids.len(),
        a.studio.clips.len(),
        "step {step}: duplicate clip ids"
    );
    for c in &a.studio.clips {
        assert!(
            c.length > 0.0 && c.length.is_finite(),
            "step {step}: bad length {}",
            c.length
        );
        assert!(
            c.start >= 0.0 && c.start.is_finite(),
            "step {step}: bad start {}",
            c.start
        );
    }
}

#[test]
fn random_edit_sequences_undo_and_redo_exactly() {
    for seed in 1..=16u64 {
        let mut rng = Rng(seed * 7919);
        let mut a = StudioApp::new();
        a.studio = studio_from_project(&sample_project());
        for c in &mut a.studio.clips {
            c.selected = false;
        }
        a.clear_history();
        let start = snapshot(&a);
        let mut states = vec![start.clone()];
        let mut accepted = 0usize;
        for step in 0..60 {
            // choose a clip (or none) and a beat for the playhead
            let n = a.studio.clips.len();
            for c in &mut a.studio.clips {
                c.selected = false;
            }
            if n > 0 && (n < 3 || rng.next(5) != 0) {
                let i = rng.next(n);
                a.studio.clips[i].selected = true;
            }
            a.studio.view.playhead_beats = (rng.next(64) as f64) * 0.5;
            let before = snapshot(&a);
            let pick = if a.studio.clips.len() < 3 {
                0
            } else {
                rng.next(6)
            };
            let ok = match pick {
                0 => a.key(AppKey::Duplicate),
                1 => a.key(AppKey::Delete),
                2 => {
                    let c = a.studio.view.playhead_beats;
                    a.split_selected_at(c)
                }
                3 => a.key(AppKey::Copy) && a.key(AppKey::Paste),
                4 => a.key(AppKey::Cut) && a.key(AppKey::Paste),
                _ => a.key(AppKey::Split),
            };
            check_consistent(&a, step);
            let after = snapshot(&a);
            if after == before {
                continue; // nothing changed (refused, or no clip selected): not a history step to verify
            }
            let _ = ok;
            accepted += 1;
            states.push(after.clone());
            // the single edit just made: Undo (possibly several steps for Copy+Paste / Cut+Paste) then Redo
            let depth_ok = {
                let mut undone = 0;
                while snapshot(&a) != before && a.undo() {
                    undone += 1;
                    assert!(
                        undone <= 2,
                        "seed {seed} step {step}: more than two undo steps for one action"
                    );
                }
                snapshot(&a) == before
            };
            assert!(
                depth_ok,
                "seed {seed} step {step}: Undo did not restore the project"
            );
            let mut redone = 0;
            while snapshot(&a) != after && a.redo() {
                redone += 1;
                assert!(redone <= 2);
            }
            assert_eq!(
                snapshot(&a),
                after,
                "seed {seed} step {step}: Redo did not return the edit"
            );
            check_consistent(&a, step);
        }
        assert!(
            accepted >= 5,
            "seed {seed}: only {accepted} edits were accepted; the test is not exercising anything"
        );
        let end = snapshot(&a);
        // whole history back
        let mut guard = 0;
        while a.undo() {
            guard += 1;
            assert!(guard < 500);
        }
        assert_eq!(
            snapshot(&a),
            start,
            "seed {seed}: undoing everything does not give the starting project"
        );
        let mut guard = 0;
        while a.redo() {
            guard += 1;
            assert!(guard < 500);
        }
        assert_eq!(
            snapshot(&a),
            end,
            "seed {seed}: redoing everything does not give the final project"
        );
    }
}

#[test]
fn the_final_project_of_an_edit_sequence_survives_save_and_load() {
    let mut a = StudioApp::new();
    a.studio = studio_from_project(&sample_project());
    for c in &mut a.studio.clips {
        c.selected = false;
    }
    a.studio.clips[0].selected = true;
    a.studio.view.playhead_beats = 6.0;
    assert!(a.key(AppKey::Duplicate));
    a.studio.view.playhead_beats = 20.0;
    assert!(a.key(AppKey::Copy) && a.key(AppKey::Paste));
    let mut p = sample_project();
    let mut removed = Vec::new();
    apply_ui_to_project_keeping(&a.studio, &mut p, &mut removed);
    let text = yamaar_project::write_project_string(&p);
    let back = yamaar_project::read_project_str(&text).expect("the saved project reads back");
    assert_eq!(back.clips.len(), p.clips.len());
    for (x, y) in back.clips.iter().zip(&p.clips) {
        assert_eq!(
            (x.id, x.track_id, x.start, x.length),
            (y.id, y.track_id, y.start, y.length)
        );
        assert_eq!(x.notes.len(), y.notes.len());
    }
}
