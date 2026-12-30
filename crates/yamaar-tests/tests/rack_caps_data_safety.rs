//! Campaign 10, Phase 2: the Beat Lab rack keeps its documented creation caps (64 patterns, 64 channels since ADR-0013's
//! 2026-12-11 amendment; it was 32 channels before). The Beat Station (until Campaign 11) had no vertical scrolling or chip
//! overflow, so more rows could be created but not reached; it now scrolls (see `beat_station_rows_scroll_vertically_and_stay_reachable`).
//! A cap is NOT allowed to cost data: a file with more patterns or channels (written by another tool or a later version) must load,
//! round-trip byte-exactly, stay editable and keep exact undo. The pattern cap is still reported by validation as a warning; the
//! channel count is not a validation problem at all (ADR-0013: validation checks structure, never counts). AUTOMATED, Linux.
mod common;
use common::*;
use yamaar_edit::manager::{ProjectCommand as C, ProjectManager};
use yamaar_model::ids::{ChannelId, PatternId};
use yamaar_model::rack::{Channel, Pattern, Rack};
use yamaar_model::Project;

fn over_cap() -> Project {
    let mut p = base_project();
    yamaar_model::rack::add_pattern(&mut p).unwrap();
    yamaar_model::rack::add_channel(&mut p, "Kick", "kick", 0xff112233, None).unwrap();
    let mut r = Rack::read(&p.raw).unwrap();
    let pat = r.patterns[0].clone();
    let ch = r.channels[0].clone();
    while r.patterns.len() < 100 {
        let id = r.patterns.len() as i64 + 1;
        r.patterns.push(Pattern {
            id: PatternId::new(id),
            name: format!("Pattern {id}"),
            ..pat.clone()
        });
    }
    while r.channels.len() < 40 {
        let id = r.channels.len() as i64 + 1;
        r.channels.push(Channel {
            id: ChannelId::new(id),
            name: format!("Channel {id}"),
            ..ch.clone()
        });
    }
    assert!(r.write(&mut p.raw));
    p
}

#[test]
fn a_rack_past_the_creation_caps_loads_round_trips_exactly_and_stays_editable() {
    let p = over_cap();
    // the rack validator reports the pattern cap; the channel count is never a problem (ADR-0013); nothing is removed
    let issues = Rack::read(&p.raw).unwrap().problems(&p);
    assert!(
        issues.iter().any(|m| m.contains("too many patterns")),
        "{issues:?}"
    );
    assert!(
        !issues.iter().any(|m| m.contains("channels")),
        "a channel count is not a validation problem: {issues:?}"
    );
    let text = yamaar_project::write_project_string(&p);
    let back = yamaar_project::read_project_str(&text).unwrap();
    let r = Rack::read(&back.raw).unwrap();
    assert_eq!(
        (r.patterns.len(), r.channels.len()),
        (100, 40),
        "nothing dropped"
    );
    assert_eq!(
        yamaar_project::write_project_string(&back),
        text,
        "byte-exact round trip"
    );
    // the manager still edits it: the old issue is not a new problem
    let mut m = ProjectManager::new(back);
    let before = m.project().clone();
    m.apply(C::SetTempo { bpm: 133.0 }).expect("edit allowed");
    assert_eq!(Rack::read(&m.project().raw).unwrap().patterns.len(), 100);
    assert!(m.undo());
    assert_eq!(m.project(), &before, "exact undo");
}

#[test]
fn creating_past_the_caps_is_refused_with_a_message_and_changes_nothing() {
    let mut p = over_cap();
    let snapshot = p.clone();
    let e = yamaar_model::rack::add_pattern(&mut p).unwrap_err();
    assert!(e.contains("at most 64 patterns"), "{e}");
    assert_eq!(p, snapshot);
    // the channel cap is 64: fill the over-cap rack (40 channels) to 64, then channel 65 is refused, changing nothing
    while Rack::read(&p.raw).unwrap().channels.len() < 64 {
        yamaar_model::rack::add_channel(&mut p, "x", "kick", 0xff000000, None).unwrap();
    }
    let at_cap = p.clone();
    let e = yamaar_model::rack::add_channel(&mut p, "x", "kick", 0xff000000, None).unwrap_err();
    assert!(e.contains("at most 64 channels"), "{e}");
    assert_eq!(p, at_cap);
}

/// A rack of `n` channels (one pattern), built the way `over_cap` builds one. Creation is not used past 64.
fn rack_with_channels(n: usize) -> Project {
    let mut p = base_project();
    yamaar_model::rack::add_pattern(&mut p).unwrap();
    yamaar_model::rack::add_channel(&mut p, "Kick", "kick", 0xff112233, None).unwrap();
    let mut r = Rack::read(&p.raw).unwrap();
    let ch = r.channels[0].clone();
    while r.channels.len() < n {
        let id = r.channels.len() as i64 + 1;
        r.channels.push(Channel {
            id: ChannelId::new(id),
            name: format!("Channel {id}"),
            ..ch.clone()
        });
    }
    assert!(r.write(&mut p.raw));
    p
}

#[test]
fn racks_of_32_33_and_64_channels_validate_clean_and_round_trip_exactly() {
    for n in [32usize, 33, 64] {
        let p = rack_with_channels(n);
        let issues = Rack::read(&p.raw).unwrap().problems(&p);
        assert!(issues.is_empty(), "{n} channels: {issues:?}");
        let text = yamaar_project::write_project_string(&p);
        let back = yamaar_project::read_project_str(&text).unwrap();
        assert_eq!(
            Rack::read(&back.raw).unwrap().channels.len(),
            n,
            "nothing dropped at {n}"
        );
        assert_eq!(
            yamaar_project::write_project_string(&back),
            text,
            "byte-exact round trip at {n} channels"
        );
    }
}

#[test]
fn creation_reaches_64_channels_and_channel_65_is_refused_without_changing_anything() {
    let mut p = rack_with_channels(32);
    for expected in 33..=64usize {
        yamaar_model::rack::add_channel(&mut p, "x", "kick", 0xff000000, None).unwrap();
        assert_eq!(Rack::read(&p.raw).unwrap().channels.len(), expected);
    }
    let at_cap = p.clone();
    let e = yamaar_model::rack::add_channel(&mut p, "x", "kick", 0xff000000, None).unwrap_err();
    assert!(e.contains("at most 64 channels"), "{e}");
    assert_eq!(
        p, at_cap,
        "a refused channel leaves the project byte-identical"
    );
}

#[test]
fn an_existing_65_channel_rack_is_kept_whole_edits_and_undoes_exactly() {
    let p = rack_with_channels(65);
    let issues = Rack::read(&p.raw).unwrap().problems(&p);
    assert!(issues.is_empty(), "existing 65 channels: {issues:?}");
    let text = yamaar_project::write_project_string(&p);
    let back = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(
        Rack::read(&back.raw).unwrap().channels.len(),
        65,
        "nothing truncated"
    );
    assert_eq!(
        yamaar_project::write_project_string(&back),
        text,
        "byte-exact round trip"
    );
    let mut m = ProjectManager::new(back);
    let before = m.project().clone();
    m.apply(C::SetTempo { bpm: 120.0 }).expect("edit allowed");
    assert!(m.undo());
    assert_eq!(m.project(), &before, "exact undo");
    // creating a 66th is refused and keeps all 65
    let m = ProjectManager::new(yamaar_project::read_project_str(&text).unwrap());
    let snapshot = m.project().clone();
    let mut q = snapshot.clone();
    let e = yamaar_model::rack::add_channel(&mut q, "x", "kick", 0xff000000, None).unwrap_err();
    assert!(e.contains("at most 64 channels"), "{e}");
    assert_eq!(Rack::read(&q.raw).unwrap().channels.len(), 65);
    assert_eq!(m.project(), &snapshot);
}

/// Campaign 11 scalability probe: what a rack well past the caps costs to save / load. Numbers are printed (`--nocapture`) and
/// recorded in docs/CAMPAIGN_11/BEAT_STATION_SCALABILITY.md; the assertions only guard exactness and a generous time bound.
#[test]
fn scale_probe_serialisation_cost_of_larger_racks() {
    use std::time::Instant;
    for (patterns, channels) in [(64usize, 32usize), (256, 128), (1024, 512)] {
        let mut p = base_project();
        yamaar_model::rack::add_pattern(&mut p).unwrap();
        yamaar_model::rack::add_channel(&mut p, "Kick", "kick", 0xff112233, None).unwrap();
        let mut r = Rack::read(&p.raw).unwrap();
        let (pat, ch) = (r.patterns[0].clone(), r.channels[0].clone());
        while r.patterns.len() < patterns {
            let id = r.patterns.len() as i64 + 1;
            r.patterns.push(Pattern {
                id: PatternId::new(id),
                name: format!("Pattern {id}"),
                ..pat.clone()
            });
        }
        while r.channels.len() < channels {
            let id = r.channels.len() as i64 + 1;
            r.channels.push(Channel {
                id: ChannelId::new(id),
                name: format!("Channel {id}"),
                ..ch.clone()
            });
        }
        assert!(r.write(&mut p.raw));
        let t0 = Instant::now();
        let text = yamaar_project::write_project_string(&p);
        let t_write = t0.elapsed();
        let t1 = Instant::now();
        let back = yamaar_project::read_project_str(&text).unwrap();
        let t_read = t1.elapsed();
        assert_eq!(
            yamaar_project::write_project_string(&back),
            text,
            "exact round trip at {patterns}x{channels}"
        );
        let r2 = Rack::read(&back.raw).unwrap();
        assert_eq!((r2.patterns.len(), r2.channels.len()), (patterns, channels));
        println!(
            "SCALE-PROBE patterns={patterns} channels={channels} bytes={} write_ms={:.1} read_ms={:.1}",
            text.len(),
            t_write.as_secs_f64() * 1e3,
            t_read.as_secs_f64() * 1e3
        );
        assert!(t_write.as_secs() < 10 && t_read.as_secs() < 10);
    }
}
