//! Connects the Dashboard's Plugin Manager page (`yamaar_ui::pluginmgr`, which knows no plug-in code) to the plug-in manager
//! back end (`yamaar_plugin_engine::PluginManager`): fills the page from the scan list and the manager settings, carries out
//! the page's actions (favourite, enable / disable, scan, cancel, add / remove folder) and follows a running scan.
//! Nothing here is simulated: every number and line on the page comes from the back end.

use std::path::{Path, PathBuf};
use yamaar_plugin_engine::{PluginManager, Row, RowStatus, ScanJob, ScanRequest};
use yamaar_ui::pluginmgr::{PmAction, PmRow, PmScan, PmState};

pub struct PmHost {
    mgr: PluginManager,
    job: Option<ScanJob>,
    /// The page was filled at least once.
    filled: bool,
    gate_changed: bool,
    /// "Add to selected track" requests the shell has to carry out (it owns the Studio state).
    adds: Vec<yamaar_ui::studio::HostedView>,
    /// The running folder dialog (its answer arrives on this channel).
    dialog: Option<std::sync::mpsc::Receiver<Result<Option<PathBuf>, String>>>,
}

/// Key prefix of the built-in effects in the page's list (they are not scanned plug-ins and have no class id).
pub const BUILTIN_PREFIX: &str = "builtin:";

/// The built-in effects the mixer can insert: (key tag, name, what it does).
pub const BUILTINS: [(&str, &str, &str); 5] = [
    ("eq", "Parametric EQ", "Equalizer"),
    ("compressor", "Compressor", "Dynamics"),
    ("reverb", "Reverb", "Reverb"),
    ("delay", "Delay", "Delay"),
    ("tune", "YamAar Tune", "Pitch correction"),
];

fn builtin_rows() -> Vec<PmRow> {
    BUILTINS
        .iter()
        .map(|(tag, name, cat)| PmRow {
            key: format!("{BUILTIN_PREFIX}{tag}"),
            name: (*name).into(),
            vendor: "Yam Aar".into(),
            category: format!("Built-in / {cat}"),
            format: "Built-in".into(),
            status: "built-in, always available".into(),
            usable: true,
            instrument: false,
            favorite: false,
            enabled: true,
        })
        .collect()
}

/// The tag of a built-in effect row key.
pub fn builtin_tag(key: &str) -> Option<&'static str> {
    let t = key.strip_prefix(BUILTIN_PREFIX)?;
    BUILTINS.iter().find(|b| b.0 == t).map(|b| b.0)
}

/// The program that shows a native folder dialog and the arguments that make it print one directory, found on `PATH`
/// (zenity / kdialog on Linux, powershell on Windows, osascript on macOS: see `file_dialog`).
pub fn folder_dialog_command(path: &std::ffi::OsStr) -> Option<(PathBuf, Vec<String>)> {
    crate::file_dialog::command(
        &crate::file_dialog::Kind::Folder,
        "Add a plug-in folder",
        path,
    )
}

/// `loaded`: instances of this class in the open project (running, stopped). `blocked`: no plug-in can run at all.
fn pm_row(r: &Row, enabled: bool, loaded: (usize, usize), blocked: bool) -> PmRow {
    let ready = r.status.usable();
    let mut status = if ready && blocked {
        "passed the check, but no plug-in can run now".to_string()
    } else {
        r.status.label()
    };
    match loaded {
        (0, 0) => {}
        (n, 0) => status.push_str(&format!("; in use ({n} running)")),
        (0, n) => status.push_str(&format!("; in use ({n} stopped)")),
        (n, m) => status.push_str(&format!("; in use ({n} running, {m} stopped)")),
    }
    PmRow {
        key: r.uid.clone(),
        name: r.name.clone(),
        vendor: r.vendor.clone(),
        category: r.category.replace('|', " / "),
        format: r.format.to_string(),
        status,
        usable: ready && !blocked,
        instrument: r.is_instrument,
        favorite: r.favorite,
        enabled,
    }
}

impl PmHost {
    pub fn open(dir: &Path) -> PmHost {
        PmHost {
            mgr: PluginManager::open_default(dir),
            job: None,
            filled: false,
            gate_changed: false,
            adds: Vec::new(),
            dialog: None,
        }
    }

    /// The page was left: the next time it opens it is filled again.
    pub fn left_page(&mut self) {
        self.filled = false;
    }

    /// Requests to put a plug-in on the selected track, oldest first.
    pub fn take_adds(&mut self) -> Vec<yamaar_ui::studio::HostedView> {
        std::mem::take(&mut self.adds)
    }

    /// True once after a scan or an enable / disable changed which plug-ins may be loaded. The caller then rebuilds the
    /// open project, so that a plug-in refused until now is loaded without waiting for the next edit.
    pub fn take_gate_changed(&mut self) -> bool {
        std::mem::take(&mut self.gate_changed)
    }

    pub fn scanning(&self) -> bool {
        self.job.is_some()
    }

    /// Fills the page from the back end (the user's place on the page is kept).
    pub fn refresh(&mut self, st: &mut PmState) {
        self.mgr.reload();
        let mut live = Self::in_use();
        if let Some(j) = &self.job {
            live.push(PathBuf::from(j.progress().current));
        }
        self.mgr.set_live(live);
        let rows = self.mgr.rows();
        let off = self.mgr.disabled();
        let mut pm = builtin_rows();
        let running = crate::plugins::existing()
            .map(|r| r.loaded_classes())
            .unwrap_or_default();
        let blocked = self.cannot_run();
        pm.extend(rows.iter().map(|r| {
            let count = |run: bool| {
                running
                    .iter()
                    .filter(|(uid, bundle, on)| {
                        *on == run && *bundle == r.bundle && uid.eq_ignore_ascii_case(&r.uid)
                    })
                    .count()
            };
            pm_row(
                r,
                !off.contains(&r.uid),
                (count(true), count(false)),
                blocked,
            )
        }));
        let recent = self.mgr.recent(64).into_iter().map(|r| r.uid).collect();
        st.set_data(pm, recent);
        st.can_scan = self.mgr.can_scan();
        if let Some(why) = self.mgr.worker_problem() {
            // the pages have a text of their own for the common case (nothing found)
            st.scan.status = if why == yamaar_plugin_engine::MISSING_WORKER {
                String::new()
            } else {
                why.to_string()
            };
        }
        st.browse_available = self.dialog.is_some()
            || std::env::var_os("PATH")
                .and_then(|p| folder_dialog_command(&p))
                .is_some();
        st.folders = self
            .mgr
            .folders()
            .into_iter()
            .map(|(p, c)| (p.display().to_string(), c))
            .collect();
        if st.folder_sel.is_some_and(|i| i >= st.folders.len()) {
            st.folder_sel = None;
        }
        st.formats = yamaar_plugin_engine::formats_text();
        let (inst, fx) = rows.iter().fold((0, 0), |(i, e), r| {
            if r.is_instrument {
                (i + 1, e)
            } else {
                (i, e + 1)
            }
        });
        st.totals =
            format!("{inst} instrument plugin(s), {fx} effect plugin(s) in the plugin list, plus {} built-in effects.", BUILTINS.len());
        st.problems = rows
            .iter()
            .filter(|r| !matches!(r.status, RowStatus::Ready | RowStatus::Disabled))
            .map(|r| format!("{} ({}): {}", r.name, r.vendor, r.status.label()))
            .chain(
                self.mgr
                    .bundle_problems()
                    .into_iter()
                    .map(|(path, status)| {
                        let file = path
                            .file_name()
                            .unwrap_or(path.as_os_str())
                            .to_string_lossy();
                        format!("{file}: {}", status.label())
                    }),
            )
            // what the running plug-ins reported (a lost worker, a refused load): the page is where the user looks
            .chain(st.host_problems.iter().cloned())
            .collect();
        let mut seen: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for r in &rows {
            seen.entry(format!("{} / {}", r.name, r.vendor).to_lowercase())
                .or_default()
                .push(format!("{}: {}", r.format, r.bundle.display()));
        }
        st.duplicates = seen
            .into_iter()
            .filter(|(_, files)| files.len() > 1)
            .flat_map(|(k, files)| {
                std::iter::once(k).chain(files.into_iter().map(|f| format!("    {f}")))
            })
            .collect();
        self.filled = true;
    }

    /// Plug-ins are loaded in the open project but none can run (or: none could, if one were added now).
    fn cannot_run(&self) -> bool {
        match crate::plugins::existing() {
            Some(r) => r.backend().unavailable_reason().is_some(),
            None => {
                self.mgr.worker_problem().is_some() && !yamaar_plugin_engine::wants_in_process()
            }
        }
    }

    /// The page opened, or a scan was asked for, and there was no usable worker: looked for again. When one is there now the
    /// plug-ins of the open project get it as well.
    fn recheck_worker(&mut self, st: &mut PmState) {
        if self.mgr.can_scan() || !self.mgr.recheck_worker() {
            return;
        }
        st.scan.status.clear(); // it said what was wrong with the worker
        if let Some(r) = crate::plugins::existing() {
            if r.backend().unavailable_reason().is_some() {
                yamaar_plugin_engine::choose_backend(&r);
                self.gate_changed = true;
            }
        }
    }

    fn in_use() -> Vec<PathBuf> {
        crate::plugins::existing()
            .map(|r| r.with_catalog(|c| c.in_use_bundles()))
            .unwrap_or_default()
    }

    /// Like `tell_registry`, but makes the registry first (adding the first plug-in to a project needs it).
    fn tell_registry_force(&self) {
        crate::plugins::ensure();
        self.tell_registry();
    }

    fn tell_registry(&self) {
        if let Some(r) = crate::plugins::existing() {
            let off = self.mgr.disabled();
            r.with_catalog(|c| {
                c.refresh(); // a scan may have added plug-ins
                c.set_disabled(off);
            });
        }
    }

    /// One pass while the page is open: first fill, queued actions, scan progress. True when the page changed.
    pub fn drive(&mut self, st: &mut PmState) -> bool {
        let mut changed = false;
        if !self.filled {
            self.recheck_worker(st);
            self.refresh(st);
            changed = true;
        }
        if let Some(rx) = &self.dialog {
            match rx.try_recv() {
                Ok(answer) => {
                    self.dialog = None;
                    st.browse_open = false;
                    changed = true;
                    st.note = match answer {
                        Ok(Some(dir)) => self.mgr.add_folder(&dir).err().unwrap_or_default(),
                        Ok(None) => String::new(),
                        Err(e) => e,
                    };
                    self.refresh(st);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.dialog = None;
                    st.browse_open = false;
                    st.note = "The folder dialog ended without an answer.".into();
                    changed = true;
                }
            }
        }
        for a in st.take_actions() {
            changed = true;
            let res = match a {
                PmAction::Favorite(k, _) | PmAction::Enable(k, _)
                    if k.starts_with(BUILTIN_PREFIX) =>
                {
                    Err("Built-in effects are always available; they cannot be disabled or favourited.".into())
                }
                PmAction::BrowseFolder => {
                    let r = self.browse(st);
                    if r.is_err() {
                        st.browse_open = false;
                    }
                    r
                }
                PmAction::Favorite(k, on) => self.mgr.set_favorite(&k, on),
                PmAction::Enable(k, on) => {
                    let r = self.mgr.set_enabled(&k, on);
                    self.tell_registry();
                    self.gate_changed = true;
                    r
                }
                PmAction::AddFolder(p) => self.mgr.add_folder(Path::new(&p)),
                PmAction::RemoveFolder(p) => self.mgr.remove_folder(Path::new(&p)),
                PmAction::Cancel => {
                    if let Some(j) = &self.job {
                        j.cancel();
                        st.scan.status = "Cancelling the scan...".into();
                    }
                    Ok(())
                }
                PmAction::Scan { full } => self.start_scan(st, full),
                PmAction::AddToTrack {
                    key,
                    name,
                    vendor,
                    instrument,
                } => {
                    if !key.starts_with(BUILTIN_PREFIX) {
                        self.tell_registry_force();
                    }
                    self.adds.push(yamaar_ui::studio::HostedView {
                        effect_id: 0,
                        format: crate::plugins::ensure().format_name(&key).into(),
                        uid: key,
                        name,
                        vendor,
                        instrument,
                        problem: String::new(),
                        latency_frames: None,
                        latency_rate: 0,
                        has_key: false,
                        params: Vec::new(),
                    });
                    Ok(())
                }
            };
            st.note = res.err().unwrap_or_default();
            self.refresh(st);
        }
        if let Some(j) = &self.job {
            let p = j.progress();
            if j.is_finished() {
                let job = self.job.take().unwrap();
                let p = job.wait();
                st.scan = PmScan {
                    running: false,
                    progress: 0.0,
                    status: String::new(),
                };
                if !p.persist_errors.is_empty() {
                    st.note = p.persist_errors.join("; ");
                }
                self.tell_registry();
                // what the scan means for the plug-ins that are loaded: the rebuild that follows carries it out
                let after = crate::plugins::existing()
                    .map(|r| r.after_scan())
                    .unwrap_or_default();
                self.gate_changed = true;
                self.refresh(st);
                st.problems.extend(after.notes.iter().cloned());
                let renewed = if after.renewed.is_empty() {
                    String::new()
                } else {
                    format!(" Started again: {}.", after.renewed.join(", "))
                };
                let skipped = if p.skipped_in_use.is_empty() {
                    String::new()
                } else {
                    format!(
                        " {} file(s) in use were not scanned.",
                        p.skipped_in_use.len()
                    )
                } + &renewed;
                st.scan.status = if let Some(why) = &p.aborted {
                    format!("The scan stopped: {why}")
                } else if p.cancelled {
                    format!(
                        "Scan cancelled after {} of {} file(s).{skipped}",
                        p.done, p.total
                    )
                } else {
                    format!(
                        "Scan finished: {} file(s); {} plugin(s) are listed as failed or unsupported.{skipped}",
                        p.done,
                        st.problems.len()
                    )
                };
            } else {
                st.scan = PmScan {
                    running: true,
                    progress: if p.total == 0 {
                        0.0
                    } else {
                        p.done as f32 / p.total as f32
                    },
                    status: format!("Scanning: {} ({} of {})", p.current, p.done, p.total),
                };
            }
            changed = true;
        }
        changed
    }

    /// Runs the system's folder dialog on its own thread (the answer is picked up by `drive`).
    fn browse(&mut self, st: &mut PmState) -> Result<(), String> {
        if self.dialog.is_some() {
            return Err("a folder dialog is already open".into());
        }
        let (exe, args) = std::env::var_os("PATH")
            .and_then(|p| folder_dialog_command(&p))
            .ok_or("No folder dialog program was found (looked for zenity and kdialog on Linux, powershell on Windows, osascript on macOS); type the path instead.")?;
        self.browse_with(st, exe, args)
    }

    fn browse_with(
        &mut self,
        st: &mut PmState,
        exe: PathBuf,
        args: Vec<String>,
    ) -> Result<(), String> {
        if self.dialog.is_some() {
            return Err("a folder dialog is already open".into());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("folder-dialog".into())
            .spawn(move || {
                let out = yamaar_core::process::quiet(&exe)
                    .args(&args)
                    .stdin(std::process::Stdio::null())
                    .stderr(std::process::Stdio::piped())
                    .output();
                let _ = tx.send(match out {
                    Err(e) => Err(format!("Could not start the folder dialog: {e}")),
                    // cancelled: the programs exit with 1 and print nothing
                    Ok(o) if o.status.code() == Some(1) => Ok(None),
                    Ok(o) if !o.status.success() => {
                        let why = String::from_utf8_lossy(&o.stderr);
                        let why = why
                            .lines()
                            .find(|l| !l.trim().is_empty())
                            .unwrap_or("it ended without an answer");
                        Err(format!("The folder dialog failed: {}", why.trim()))
                    }
                    Ok(o) => {
                        let t = String::from_utf8_lossy(&o.stdout).trim().to_string();
                        Ok(if t.is_empty() {
                            None
                        } else {
                            Some(PathBuf::from(t))
                        })
                    }
                });
            })
            .map_err(|e| format!("Could not start the folder dialog: {e}"))?;
        self.dialog = Some(rx);
        st.browse_open = true;
        Ok(())
    }

    fn start_scan(&mut self, st: &mut PmState, full: bool) -> Result<(), String> {
        if self.job.is_some() {
            return Err("a scan is already running".into());
        }
        self.recheck_worker(st);
        let loaded = Self::in_use();
        let inside = crate::plugins::existing()
            .is_some_and(|r| r.backend() == yamaar_plugin_engine::Backend::InProcess);
        let job = self.mgr.start_scan(ScanRequest {
            force: full,
            rescan_suspects: full,
            in_use: if inside { loaded.clone() } else { Vec::new() },
            loaded,
            ..Default::default()
        })?;
        st.scan = PmScan {
            running: true,
            progress: 0.0,
            status: "Starting the scan...".into(),
        };
        self.job = Some(job);
        Ok(())
    }
}

impl Drop for PmHost {
    fn drop(&mut self) {
        if let Some(j) = self.job.take() {
            j.cancel();
            let _ = j.wait();
        }
    }
}

#[cfg(all(test, unix))] // the tests use Unix file permissions (CR-2: not built on Windows)
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("yamaar-pm-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn drive_until(h: &mut PmHost, st: &mut PmState, done: impl Fn(&PmState) -> bool) {
        let t0 = std::time::Instant::now();
        while !done(st) {
            h.drive(st);
            assert!(t0.elapsed().as_secs() < 10, "the dialog never answered");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn built_in_rows_are_listed_first_and_are_not_vst3() {
        let dir = temp("rows");
        let mut h = PmHost::open(&dir);
        let mut st = PmState::default();
        h.drive(&mut st);
        let b: Vec<&PmRow> = st.rows.iter().filter(|r| r.format == "Built-in").collect();
        assert_eq!(b.len(), BUILTINS.len());
        for r in &b {
            assert!(r.key.starts_with(BUILTIN_PREFIX) && r.usable && r.enabled && !r.instrument);
            assert!(r.category.starts_with("Built-in"));
            assert!(builtin_tag(&r.key).is_some());
        }
        assert!(st
            .rows
            .iter()
            .all(|r| r.format != "VST3" || !r.key.starts_with(BUILTIN_PREFIX)));
        // YamAar Tune is a built-in effect like the others
        assert!(st
            .rows
            .iter()
            .any(|r| r.name == "YamAar Tune" && r.key == "builtin:tune"));
        // they show on the Effects tab and are found by search
        st.tab = 1;
        st.search = "compress".into();
        assert!(st.visible().iter().any(|r| r.key == "builtin:compressor"));
        // the old name of the pitch effect and today's
        for q in ["Yam Aar Tune", "Yam Aar", "YamAar", "YamAar Tune", "Tune"] {
            st.search = q.into();
            let v = st.visible();
            let r = v.iter().find(|r| r.key == "builtin:tune");
            assert_eq!(r.map(|r| r.name.as_str()), Some("YamAar Tune"), "{q:?}");
        }
        assert!(builtin_tag("builtin:nothing").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn built_in_rows_cannot_be_disabled_or_favourited_and_can_be_added() {
        let dir = temp("act");
        let mut h = PmHost::open(&dir);
        let mut st = PmState::default();
        h.drive(&mut st);
        st.actions
            .push(PmAction::Enable("builtin:eq".into(), false));
        h.drive(&mut st);
        assert!(st.note.contains("always available"), "{}", st.note);
        assert!(
            st.rows
                .iter()
                .find(|r| r.key == "builtin:eq")
                .unwrap()
                .enabled
        );
        st.actions
            .push(PmAction::Favorite("builtin:eq".into(), true));
        h.drive(&mut st);
        assert!(st.note.contains("always available"));
        st.actions.push(PmAction::AddToTrack {
            key: "builtin:reverb".into(),
            name: "Reverb".into(),
            vendor: "Yam Aar".into(),
            instrument: false,
        });
        h.drive(&mut st);
        let adds = h.take_adds();
        assert_eq!(adds.len(), 1);
        assert_eq!(builtin_tag(&adds[0].uid), Some("reverb"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_dialog_program_is_found_on_the_path_and_nothing_is_invented_when_absent() {
        let bin = temp("bin");
        assert!(folder_dialog_command(bin.as_os_str()).is_none());
        let exe = bin.join("kdialog");
        std::fs::write(&exe, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (found, args) = folder_dialog_command(bin.as_os_str()).unwrap();
        assert_eq!(found, exe);
        assert!(args.contains(&"--getexistingdirectory".to_string()));
        let _ = std::fs::remove_dir_all(&bin);
    }

    /// The "dialog" here is a small shell script that prints a folder: it stands in for zenity / kdialog, so this proves the
    /// plumbing (thread, answer, validation, persistence) and NOT that a real dialog works.
    #[test]
    fn a_folder_chosen_in_the_dialog_is_added_persisted_and_duplicates_and_cancel_are_handled() {
        let dir = temp("dlg");
        let pick = temp("pick");
        let script = dir.join("dialog.sh");
        std::fs::write(&script, format!("#!/bin/sh\necho '{}'\n", pick.display())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut h = PmHost::open(&dir);
        let mut st = PmState::default();
        h.drive(&mut st);
        h.browse_with(&mut st, script.clone(), vec![]).unwrap();
        assert!(st.browse_open);
        assert!(
            h.browse_with(&mut st, script.clone(), vec![]).is_err(),
            "one dialog at a time"
        );
        drive_until(&mut h, &mut st, |s| !s.browse_open);
        let here = pick.display().to_string();
        assert!(
            st.folders.iter().any(|(p, custom)| *p == here && *custom),
            "{:?}",
            st.folders
        );
        // persisted: a new host on the same settings folder sees it
        drop(h);
        let mut h2 = PmHost::open(&dir);
        let mut st2 = PmState::default();
        h2.drive(&mut st2);
        assert!(st2.folders.iter().any(|(p, c)| *p == here && *c));
        // the same folder again: refused with a message, not listed twice
        h2.browse_with(&mut st2, script.clone(), vec![]).unwrap();
        drive_until(&mut h2, &mut st2, |s| !s.browse_open);
        assert!(st2.note.contains("already searched"), "{}", st2.note);
        assert_eq!(st2.folders.iter().filter(|(p, _)| *p == here).count(), 1);
        // a cancelled dialog (exit 1, no output) changes nothing and says nothing
        let cancel = dir.join("cancel.sh");
        std::fs::write(&cancel, "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::set_permissions(&cancel, std::fs::Permissions::from_mode(0o755)).unwrap();
        let n = st2.folders.len();
        h2.browse_with(&mut st2, cancel, vec![]).unwrap();
        drive_until(&mut h2, &mut st2, |s| !s.browse_open);
        assert!(st2.note.is_empty());
        assert_eq!(st2.folders.len(), n);
        // a path that is not a folder is refused
        let bad = dir.join("bad.sh");
        std::fs::write(&bad, "#!/bin/sh\necho /definitely/not/here\n").unwrap();
        std::fs::set_permissions(&bad, std::fs::Permissions::from_mode(0o755)).unwrap();
        h2.browse_with(&mut st2, bad, vec![]).unwrap();
        drive_until(&mut h2, &mut st2, |s| !s.browse_open);
        assert!(st2.note.contains("not a folder"), "{}", st2.note);
        // and the folder can be removed again
        st2.actions.push(PmAction::RemoveFolder(here.clone()));
        h2.drive(&mut st2);
        assert!(!st2.folders.iter().any(|(p, _)| *p == here));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&pick);
    }

    /// What the running plug-ins report (no worker, a lost worker) belongs on the page the user looks at, not only in the
    /// terminal: the shell puts those lines in `host_problems` and the page shows them with the scan's own problems.
    #[test]
    fn what_the_running_plugins_report_is_shown_with_the_scan_problems() {
        let dir = temp("hostproblem");
        let mut h = PmHost::open(&dir);
        let mut st = PmState::default();
        h.drive(&mut st);
        assert!(st.problems.is_empty(), "{:?}", st.problems);
        st.host_problems
            .push(yamaar_plugin_engine::MISSING_WORKER.to_string());
        h.refresh(&mut st);
        assert_eq!(st.problems.len(), 1, "{:?}", st.problems);
        assert!(
            st.problems[0].contains("yamaar-plugin-worker")
                && st.problems[0].contains("cargo build --release"),
            "{:?}",
            st.problems
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn disabling_a_plugin_asks_for_the_open_project_to_be_rebuilt_once() {
        let dir = temp("gate");
        let mut h = PmHost::open(&dir);
        let mut st = PmState::default();
        h.drive(&mut st);
        assert!(!h.take_gate_changed(), "opening the page changes nothing");
        st.actions.push(PmAction::Enable("0".repeat(32), false));
        h.drive(&mut st);
        assert!(h.take_gate_changed());
        assert!(!h.take_gate_changed());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
