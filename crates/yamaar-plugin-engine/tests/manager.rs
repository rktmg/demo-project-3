//! CP09e back end: the plug-in manager (list, status, search, favourites, recent, enable, folders, scan job).
//! Real worker process, real fixture bundles, no mocks.
mod common;
use common::*;
use yamaar_plugin_engine::{
    Catalog, KindFilter, PluginManager, Query, RowStatus, ScanRequest, ValidationPolicy,
};
use yamaar_plugin_sandbox::store::{Store, TAG_IN_PROGRESS, TAG_OK};

fn manager(name: &str) -> (PluginManager, std::path::PathBuf, std::path::PathBuf) {
    let bdir = test_dir(&format!("{name}-bundles"));
    let b = bundle(&bdir, "Fixture");
    let cfg = scan_into(&format!("{name}-cfg"), std::slice::from_ref(&b));
    (
        PluginManager::open(&cfg, Some(scan_options().worker)),
        cfg,
        b,
    )
}

#[test]
fn the_list_has_real_status_kind_and_search() {
    let (m, _cfg, _b) = manager("mgr-list");
    let rows = m.rows();
    let by = |uid: &str| rows.iter().find(|r| r.uid == uid).unwrap().clone();
    assert_eq!(by(&gain_uid()).status, RowStatus::Ready);
    assert!(by(&synth_uid()).is_instrument);
    assert!(!by(&gain_uid()).is_instrument);
    assert!(
        matches!(
            by(&bad_process_uid()).status,
            RowStatus::Ready | RowStatus::ValidationFailed(_)
        ),
        "{:?}",
        by(&bad_process_uid()).status
    );
    let q = |text: &str, kind| {
        m.query(&Query {
            text: text.into(),
            kind,
            ..Default::default()
        })
    };
    assert!(q("", KindFilter::Instruments)
        .iter()
        .all(|r| r.is_instrument));
    assert!(q("", KindFilter::Effects).iter().all(|r| !r.is_instrument));
    assert_eq!(
        q("", KindFilter::Instruments).len() + q("", KindFilter::Effects).len(),
        rows.len()
    );
    let name = by(&gain_uid()).name;
    let hits = q(&name.to_uppercase(), KindFilter::All);
    assert!(
        hits.iter().any(|r| r.uid == gain_uid()),
        "search is case-insensitive"
    );
    assert!(q("no such plug-in anywhere", KindFilter::All).is_empty());
    assert!(m
        .query(&Query {
            usable_only: true,
            ..Default::default()
        })
        .iter()
        .all(|r| r.status.usable()));
    assert!(!m.manufacturers().is_empty());
}

#[test]
fn favourites_recent_and_disabled_persist_and_the_gate_obeys() {
    let (mut m, cfg, _b) = manager("mgr-prefs");
    m.set_favorite(&gain_uid(), true).unwrap();
    m.record_use(&synth_uid(), 1_000).unwrap();
    m.record_use(&gain_uid(), 2_000).unwrap();
    m.set_enabled(&latency_uid(), false).unwrap();
    // a second manager over the same folder sees the same choices
    let m2 = PluginManager::open(&cfg, None);
    let rows = m2.rows();
    assert!(rows.iter().find(|r| r.uid == gain_uid()).unwrap().favorite);
    assert!(!rows.iter().find(|r| r.uid == synth_uid()).unwrap().favorite);
    assert_eq!(
        rows.iter().find(|r| r.uid == latency_uid()).unwrap().status,
        RowStatus::Disabled
    );
    let recent: Vec<String> = m2.recent(5).into_iter().map(|r| r.uid).collect();
    assert_eq!(recent, vec![gain_uid(), synth_uid()], "newest first");
    assert!(m2
        .query(&Query {
            favorites_only: true,
            ..Default::default()
        })
        .iter()
        .all(|r| r.favorite));
    // the gate refuses what is disabled, and accepts it again when enabled
    let mut cat = Catalog::load(&cfg, ValidationPolicy::RequirePassed);
    assert!(cat.check(&latency_uid()).is_ok());
    cat.set_disabled(m2.disabled());
    assert!(cat.check(&latency_uid()).unwrap_err().contains("disabled"));
    assert!(cat.check(&gain_uid()).is_ok());
    m.set_enabled(&latency_uid(), true).unwrap();
    cat.set_disabled(PluginManager::open(&cfg, None).disabled());
    assert!(cat.check(&latency_uid()).is_ok());
}

#[test]
fn unknown_settings_fields_survive_and_a_damaged_file_is_set_aside() {
    let (mut m, cfg, _b) = manager("mgr-raw");
    m.set_favorite(&gain_uid(), true).unwrap();
    let path = cfg.join(yamaar_plugin_engine::manager::SETTINGS_FILE);
    let text = std::fs::read_to_string(&path).unwrap();
    let edited = text.replacen("{", "{\n  \"futureField\": {\"keep\": 7},", 1);
    std::fs::write(&path, edited).unwrap();
    let mut m = PluginManager::open(&cfg, None);
    m.set_enabled(&latency_uid(), false).unwrap();
    let after = std::fs::read_to_string(&path).unwrap();
    assert!(
        after.contains("futureField") && after.contains("keep"),
        "{after}"
    );
    // damaged
    std::fs::write(&path, "{ not json").unwrap();
    let mut m = PluginManager::open(&cfg, None);
    let notes = m.take_notes();
    assert!(
        notes.iter().any(|n| n.contains("could not be read")),
        "{notes:?}"
    );
    assert!(cfg
        .join(format!(
            "{}.unreadable",
            yamaar_plugin_engine::manager::SETTINGS_FILE
        ))
        .exists());
    assert!(m.disabled().is_empty(), "defaults after a damaged file");
}

#[test]
fn missing_changed_and_suspect_bundles_are_shown_as_such() {
    let (m, cfg, b) = manager("mgr-status");
    assert_eq!(
        m.rows()
            .iter()
            .find(|r| r.uid == gain_uid())
            .unwrap()
            .status,
        RowStatus::Ready
    );
    // changed: touch a file inside the bundle
    let so = std::fs::read_dir(b.join("Contents").join(ARCH_DIR))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut bytes = std::fs::read(&so).unwrap();
    bytes.push(0);
    std::fs::write(&so, bytes).unwrap();
    assert_eq!(
        m.rows()
            .iter()
            .find(|r| r.uid == gain_uid())
            .unwrap()
            .status,
        RowStatus::Changed
    );
    // the gate agrees: a changed bundle is not activated
    let cat = Catalog::load(&cfg, ValidationPolicy::RequirePassed);
    assert!(cat.check(&gain_uid()).unwrap_err().contains("changed"));
    // missing
    std::fs::remove_dir_all(&b).unwrap();
    assert_eq!(
        m.rows()
            .iter()
            .find(|r| r.uid == gain_uid())
            .unwrap()
            .status,
        RowStatus::Missing
    );
    // suspect (an application that ended while the bundle was loaded)
    let (_m2, cfg2, _b2) = manager("mgr-suspect");
    let mut st = Store::load(&cfg2).0;
    let mut e = st.entries[0].clone();
    e.tag = TAG_IN_PROGRESS.into();
    st.upsert(e);
    st.save(&cfg2).unwrap();
    let m3 = PluginManager::open(&cfg2, None);
    assert!(matches!(m3.rows()[0].status, RowStatus::Suspect(_)));
    assert_eq!(m3.suspects().len(), 1);
}

#[test]
fn a_scan_job_reports_real_progress_validates_and_refreshes_the_list() {
    let cfg = test_dir("mgr-scan-cfg");
    let folder = test_dir("mgr-scan-folder");
    bundle(&folder, "FixtureA");
    bundle(&folder, "FixtureB");
    let mut m = PluginManager::open(&cfg, Some(scan_options().worker));
    assert!(m.rows().is_empty());
    m.add_folder(&folder).unwrap();
    assert!(m.add_folder(&folder).is_err(), "no duplicates");
    assert!(
        m.add_folder(&folder.join("nope")).is_err(),
        "must be a folder"
    );
    let job = m.start_scan(ScanRequest::default()).unwrap();
    let end = job.wait();
    assert!(
        end.finished && !end.cancelled && end.aborted.is_none(),
        "{end:?}"
    );
    assert_eq!(end.total, 2);
    assert_eq!(end.done, 2);
    assert_eq!(end.lines.len(), 2, "{:?}", end.lines);
    m.reload();
    let rows = m.rows();
    assert!(rows
        .iter()
        .any(|r| r.uid == gain_uid() && r.status == RowStatus::Ready));
    // a second scan uses the saved results
    let again = m.start_scan(ScanRequest::default()).unwrap().wait();
    assert!(
        again.lines.iter().all(|l| l.contains("saved result")),
        "{:?}",
        again.lines
    );
    // loaded bundles are not scanned
    let in_use = vec![folder.join("FixtureA.vst3")];
    let skipped = m
        .start_scan(ScanRequest {
            in_use: in_use.clone(),
            ..Default::default()
        })
        .unwrap()
        .wait();
    assert_eq!(skipped.total, 1);
    assert_eq!(skipped.skipped_in_use.len(), 1);
    // folders can be removed again
    m.remove_folder(&folder).unwrap();
    assert!(m.remove_folder(&folder).is_err());
}

#[test]
fn cancelling_a_scan_stops_it_and_no_worker_is_a_clear_error() {
    let cfg = test_dir("mgr-cancel-cfg");
    let folder = test_dir("mgr-cancel-folder");
    for i in 0..6 {
        bundle(&folder, &format!("Fix{i}"));
    }
    let mut m = PluginManager::open(&cfg, Some(scan_options().worker));
    m.add_folder(&folder).unwrap();
    let job = m.start_scan(ScanRequest::default()).unwrap();
    job.cancel();
    let end = job.wait();
    assert!(end.finished);
    // the cancel may arrive before, during or after the work: either it stopped early or everything was done
    assert!(end.done <= end.total);
    assert!(end.cancelled || end.done == end.total, "{end:?}");
    assert!(
        !end.cancelled || end.done < end.total,
        "a cancelled job did not finish all bundles: {end:?}"
    );
    let none = PluginManager::open(&cfg, None);
    assert!(none
        .start_scan(ScanRequest::default())
        .err()
        .unwrap()
        .contains("worker"));
}

#[test]
fn a_bundle_that_failed_before_listing_anything_is_reported_as_a_problem() {
    let bdir = test_dir("mgr-noclass-bundles");
    let good = bundle(&bdir, "Fixture");
    let crash = bundle(&bdir, "CrashOnEntry");
    let junk = bdir.join("Junk.vst3");
    std::fs::create_dir_all(&junk).unwrap();
    let cfg = scan_into("mgr-noclass-cfg", &[good, crash.clone(), junk.clone()]);
    let m = PluginManager::open(&cfg, None);
    assert!(m
        .rows()
        .iter()
        .all(|r| r.bundle != crash && r.bundle != junk));
    let problems = m.bundle_problems();
    let of = |p: &std::path::Path| problems.iter().find(|x| x.0 == p).map(|x| x.1.clone());
    assert!(
        matches!(of(&crash), Some(RowStatus::Suspect(_))),
        "{problems:?}"
    );
    assert!(
        matches!(of(&junk), Some(RowStatus::LoadFailed(_))),
        "{problems:?}"
    );
    assert_eq!(problems.len(), 2);
}

#[test]
fn a_loaded_plugin_is_not_listed_as_a_suspect() {
    let (mut m, cfg, b) = manager("mgr-live");
    let mut cat = Catalog::load(&cfg, ValidationPolicy::RequirePassed);
    cat.mark_in_use(&b);
    m.reload();
    let status = |m: &PluginManager| {
        m.rows()
            .into_iter()
            .find(|r| r.uid == gain_uid())
            .unwrap()
            .status
    };
    assert!(
        matches!(status(&m), RowStatus::Suspect(_)),
        "nobody says it is in use: the application may have died"
    );
    m.set_live(cat.in_use_bundles());
    assert_eq!(status(&m), RowStatus::Ready);
    cat.release(&b);
    m.set_live(Vec::new());
    m.reload();
    assert_eq!(status(&m), RowStatus::Ready);
}

#[test]
fn the_hosts_marks_do_not_undo_what_a_scan_saved_meanwhile() {
    let (_m, cfg, b) = manager("mgr-two-writers");
    let mut cat = Catalog::load(&cfg, ValidationPolicy::RequirePassed);
    // a scan adds another bundle after the host read the list
    let other = bundle(&test_dir("mgr-two-writers-more"), "CrashOnEntry");
    let (mut scanned, _) = Store::load(&cfg);
    let rep = yamaar_plugin_sandbox::scan::scan_bundles(
        std::slice::from_ref(&other),
        &scan_options(),
        Some((&mut scanned, &cfg)),
        &std::sync::atomic::AtomicBool::new(false),
    );
    assert_eq!(rep.bundles.len(), 1);
    let has_other = || Store::load(&cfg).0.find(&other.to_string_lossy()).is_some();
    cat.mark_in_use(&b);
    assert!(has_other(), "marking dropped the scan's result");
    // the mark is a field of its own: the entry's own status, which the scanner owns, is left exactly as it was
    let marked = Store::load(&cfg)
        .0
        .find(&b.to_string_lossy())
        .unwrap()
        .clone();
    assert!(marked.in_use, "the bundle is marked while it is loaded");
    assert_eq!(
        marked.tag, TAG_OK,
        "the mark must not touch the scan result"
    );
    assert!(marked.is_suspect(), "anyone else must treat it as in use");
    cat.release(&b);
    assert!(has_other(), "releasing dropped the scan's result");
    let freed = Store::load(&cfg)
        .0
        .find(&b.to_string_lossy())
        .unwrap()
        .clone();
    assert!(!freed.in_use && freed.tag == TAG_OK && !freed.is_suspect());
}

#[test]
fn a_worker_that_never_starts_stops_the_whole_job_after_three_bundles() {
    let bdir = test_dir("mgr-noworker-bundles");
    let bundles: Vec<_> = (0..6).map(|i| bundle(&bdir, &format!("Fix{i}"))).collect();
    let cfg = test_dir("mgr-noworker-cfg");
    let mut w = scan_options().worker;
    w.worker_path = bdir.join("there-is-no-worker");
    let m = PluginManager::open(&cfg, Some(w));
    let p = m
        .start_scan(ScanRequest {
            bundles,
            ..Default::default()
        })
        .unwrap()
        .wait();
    assert!(
        p.aborted
            .as_deref()
            .is_some_and(|w| w.contains("3 workers")),
        "{p:?}"
    );
    assert_eq!(p.done, 3);
}

#[test]
fn rescan_all_recovers_a_suspect_and_a_failed_validation_and_the_project_can_load_it() {
    let (m, cfg, b) = manager("mgr-recover");
    // as left by an application that died with the plug-in loaded, and by an older build that failed its validation
    let key = b.to_string_lossy().to_string();
    let (mut store, _) = Store::load(&cfg);
    let mut e = store.find(&key).unwrap().clone();
    e.tag = TAG_IN_PROGRESS.into();
    for c in &mut e.classes {
        c.validation = "failed: an old verdict".into();
    }
    store.upsert(e);
    store.save(&cfg).unwrap();

    let reg = yamaar_plugin_engine::PluginRegistry::new(Catalog::load(
        &cfg,
        ValidationPolicy::RequirePassed,
    ));
    assert!(
        reg.new_effect(1, &gain_uid()).is_err(),
        "a suspect is refused"
    );

    let scan = |full: bool| {
        m.start_scan(ScanRequest {
            bundles: vec![b.clone()],
            force: full,
            rescan_suspects: full,
            ..Default::default()
        })
        .unwrap()
        .wait()
    };
    scan(false);
    reg.with_catalog(|c| c.refresh());
    assert!(
        reg.new_effect(1, &gain_uid()).is_err(),
        "a plain Scan does not try a suspect again"
    );
    scan(true);
    reg.with_catalog(|c| c.refresh());
    reg.new_effect(1, &gain_uid())
        .expect("Rescan All recovers it");
}
