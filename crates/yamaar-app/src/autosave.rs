//! Auto-save: recovery copies of unsaved work.
//!
//! Three different things exist and they never share files:
//! * a **manual save** writes the project file the user chose (`write_project_file` in the shell),
//! * a **backup** is the previous project file kept as `<name>.bak` by that save (the "Keep a backup" switch),
//! * an **auto-save** is a *recovery copy* in `<settings folder>/recovery/`, written only while the switch is on, a project is
//!   open and it changed since the last save. It never touches the project file, so the original cannot be overwritten by it.
//!
//! Recovery copies use the codec of `yamaar_project::recovery` (checksummed, two alternating slots per project, so a crash
//! in the middle of a write leaves the other slot intact). A clean quit and a manual save remove the copies they make obsolete;
//! what is left after a crash is offered on the Projects page the next time the program starts.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use yamaar_model::Project;
use yamaar_project::recovery::{self, Entry};

/// Intervals the Settings page offers, in seconds.
pub const INTERVALS: [u32; 5] = [15, 30, 60, 120, 300];
pub const DEFAULT_INTERVAL: u32 = 60;
/// Recovery copies older than this are deleted when the program starts.
const MAX_AGE_DAYS: i64 = 14;
pub const EXT: &str = "yrec";

/// A recovery copy left by an earlier session.
#[derive(Clone, Debug, PartialEq)]
pub struct Recovered {
    pub path: PathBuf,
    pub project_id: String,
    pub project_name: String,
    pub saved_at_ms: i64,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn clean(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(60)
        .collect()
}

/// Identifies this process: pid and start time. Every session id of this process starts with it.
pub fn process_tag() -> &'static str {
    static TAG: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TAG.get_or_init(|| format!("s{}-{}", std::process::id(), now_ms()))
}

pub struct AutoSave {
    dir: Option<PathBuf>,
    session: String,
    seq: i64,
    slot_b: bool,
    last_at: Instant,
    /// What the project looked like at the last save / open / auto-save: (project id, hash of its text).
    baseline: Option<(String, u64)>,
    /// Recovery copies written this session.
    pub written: u32,
}

impl AutoSave {
    /// `config`: the settings folder; `None` = nowhere to write (nothing is ever saved).
    pub fn new(config: Option<&Path>) -> AutoSave {
        AutoSave {
            dir: config.map(|c| c.join("recovery")),
            session: {
                static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                format!(
                    "{}-{}",
                    process_tag(),
                    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                )
            },
            seq: 0,
            slot_b: false,
            last_at: Instant::now(),
            baseline: None,
            written: 0,
        }
    }

    pub fn session(&self) -> &str {
        &self.session
    }

    fn hash(p: &Project) -> u64 {
        recovery::fnv1a64(yamaar_project::write_project_string(p).as_bytes())
    }

    /// A project was opened or created: what it looks like now is the clean state (nothing to recover until it changes).
    pub fn note_baseline(&mut self, p: &Project) {
        self.baseline = Some((p.id.clone(), Self::hash(p)));
        self.last_at = Instant::now();
    }

    /// The user saved: the project is clean again, and every recovery copy of it (from any session) is obsolete.
    pub fn note_manual_save(&mut self, p: &Project, text: &str) {
        self.baseline = Some((p.id.clone(), recovery::fnv1a64(text.as_bytes())));
        if let Some(dir) = &self.dir {
            for (path, e) in entries(dir) {
                if e.project_id == p.id {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }

    /// True when the next [`tick`](Self::tick) with these arguments looks at the project. The caller then collects what the
    /// project does not hold yet (the settings of running plug-ins), which would be too much work for every frame.
    pub fn due(&self, now: Instant, enabled: bool, secs: u32) -> bool {
        self.dir.is_some()
            && enabled
            && now.duration_since(self.last_at) >= Duration::from_secs(secs.max(1) as u64)
    }

    /// Call every frame. Writes a recovery copy when the switch is on, `secs` passed since the last check, and the open
    /// project changed since it was last saved / auto-saved. `Some(Err(..))` = the copy could not be written.
    pub fn tick(
        &mut self,
        now: Instant,
        enabled: bool,
        secs: u32,
        project: Option<&Project>,
    ) -> Option<Result<PathBuf, String>> {
        let (Some(_), Some(p)) = (self.dir.as_ref(), project) else {
            self.last_at = now;
            return None;
        };
        if !enabled {
            self.last_at = now; // switched off: nothing is written, and the timer starts again when it is switched on
            return None;
        }
        if now.duration_since(self.last_at) < Duration::from_secs(secs.max(1) as u64) {
            return None;
        }
        self.last_at = now;
        self.write_if_changed(p)
    }

    /// The project is about to be replaced (another project opened, the demo opened): when it has unsaved changes a recovery copy is
    /// written NOW, whatever the switch and the timer say, so replacing it cannot lose them. `None`: nothing to protect or nowhere to write.
    pub fn protect(&mut self, project: &Project) -> Option<Result<PathBuf, String>> {
        self.dir.as_ref()?;
        self.write_if_changed(project)
    }

    fn write_if_changed(&mut self, p: &Project) -> Option<Result<PathBuf, String>> {
        let dir = self.dir.clone()?;
        let text = yamaar_project::write_project_string(p);
        let h = recovery::fnv1a64(text.as_bytes());
        if self.baseline.as_ref() == Some(&(p.id.clone(), h)) {
            return None; // unchanged since the last save: nothing to protect
        }
        self.seq += 1;
        let entry = Entry {
            session_id: self.session.clone(),
            project_id: p.id.clone(),
            project_name: p.name.clone(),
            sequence: self.seq,
            saved_at_ms: now_ms(),
            document_json: text,
        };
        let name = format!(
            "{}-{}-{}.{EXT}",
            self.session,
            clean(&p.id),
            if self.slot_b { "b" } else { "a" }
        );
        self.slot_b = !self.slot_b;
        let path = dir.join(name);
        let r = std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|_| {
                yamaar_project::store::write_atomic(&path, recovery::encode(&entry).as_bytes())
                    .map_err(|e| e.to_string())
            });
        Some(match r {
            Ok(()) => {
                self.baseline = Some((p.id.clone(), h));
                self.written += 1;
                Ok(path)
            }
            Err(e) => Err(format!("auto-save failed: {e}")),
        })
    }

    /// A clean quit: this session's recovery copies are no longer needed. (After a crash this never runs, which is the point.)
    pub fn finish(&mut self) {
        if let Some(dir) = &self.dir {
            for (path, e) in entries(dir) {
                if e.session_id == self.session {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }
}

/// Every valid recovery file of `dir`: (path, entry). Damaged or foreign files are skipped (never deleted here).
fn entries(dir: &Path) -> Vec<(PathBuf, Entry)> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    rd.flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == EXT))
        .filter_map(|p| {
            let bytes = std::fs::read(&p).ok()?;
            recovery::decode(&bytes).ok().map(|e| (p, e))
        })
        .collect()
}

/// The newest valid copy of each project left in `<config>/recovery` by sessions other than `own_session`, newest first.
/// Copies older than 14 days are deleted.
pub fn recoverable(config: &Path, own_session: &str) -> Vec<Recovered> {
    let dir = config.join("recovery");
    let cutoff = now_ms() - MAX_AGE_DAYS * 24 * 3600 * 1000;
    let mut best: Vec<(PathBuf, Entry)> = Vec::new();
    for (path, e) in entries(&dir) {
        if e.saved_at_ms < cutoff {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        if e.session_id == own_session {
            continue;
        }
        match best.iter_mut().find(|(_, b)| b.project_id == e.project_id) {
            Some(slot) => {
                if e.saved_at_ms > slot.1.saved_at_ms
                    || (e.saved_at_ms == slot.1.saved_at_ms && e.sequence > slot.1.sequence)
                {
                    *slot = (path, e);
                }
            }
            None => best.push((path, e)),
        }
    }
    best.sort_by_key(|(_, e)| std::cmp::Reverse(e.saved_at_ms));
    best.into_iter()
        .map(|(path, e)| Recovered {
            path,
            project_id: e.project_id,
            project_name: e.project_name,
            saved_at_ms: e.saved_at_ms,
        })
        .collect()
}

/// What the Projects page lists: the copies left by *earlier* runs (never this process's own).
pub fn recoverable_by_earlier_runs(config: &Path) -> Vec<Recovered> {
    let mine = process_tag();
    let all = recoverable(config, "");
    all.into_iter()
        .filter(|r| {
            std::fs::read(&r.path)
                .ok()
                .and_then(|b| recovery::decode(&b).ok())
                .is_some_and(|e| !e.session_id.starts_with(mine))
        })
        .collect()
}

/// Reads a recovery copy back into a project (the caller opens it as an *unsaved* project, so the original file is never
/// replaced unless the user saves over it on purpose).
pub fn open_recovered(path: &Path) -> Result<Project, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let e = recovery::decode(&bytes).map_err(|why| format!("{} {why}", path.display()))?;
    yamaar_project::read_project_bytes(e.document_json.as_bytes())
        .map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use yamaar_model::{Track, TrackKind};

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("yamaar-autosave-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }
    fn project(name: &str) -> Project {
        let mut p = Project::new("p1", name);
        p.tracks = vec![Track::new(1, "Keys", TrackKind::Midi)];
        p
    }
    const S: u32 = 30;

    #[test]
    fn nothing_is_written_while_off_without_a_project_or_without_changes() {
        let cfg = tmp("none");
        let mut a = AutoSave::new(Some(&cfg));
        let t0 = Instant::now();
        let p = project("Song");
        a.note_baseline(&p);
        assert!(
            a.tick(t0 + Duration::from_secs(100), true, S, None)
                .is_none(),
            "no project open"
        );
        assert!(
            a.tick(t0 + Duration::from_secs(200), true, S, Some(&p))
                .is_none(),
            "unchanged"
        );
        let mut q = p.clone();
        q.name = "Changed".into();
        assert!(
            a.tick(t0 + Duration::from_secs(300), false, S, Some(&q))
                .is_none(),
            "switched off"
        );
        assert!(
            a.tick(t0 + Duration::from_secs(310), true, S, Some(&q))
                .is_none(),
            "the timer restarts when switched on"
        );
        assert!(!cfg.join("recovery").exists(), "nothing was created");
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn a_changed_project_is_copied_on_the_interval_into_alternating_slots_and_never_over_the_original(
    ) {
        let cfg = tmp("write");
        let orig = cfg.join("song.json");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(&orig, b"ORIGINAL").unwrap();
        let mut a = AutoSave::new(Some(&cfg));
        let t0 = Instant::now();
        let mut p = project("Song");
        a.note_baseline(&p);
        p.name = "Edit 1".into();
        assert!(
            a.tick(t0 + Duration::from_secs(10), true, S, Some(&p))
                .is_none(),
            "interval not over"
        );
        let first = a
            .tick(t0 + Duration::from_secs(40), true, S, Some(&p))
            .unwrap()
            .unwrap();
        p.name = "Edit 2".into();
        let second = a
            .tick(t0 + Duration::from_secs(80), true, S, Some(&p))
            .unwrap()
            .unwrap();
        assert_ne!(first, second, "alternating slots");
        assert!(
            a.tick(t0 + Duration::from_secs(120), true, S, Some(&p))
                .is_none(),
            "no change since the last copy"
        );
        p.name = "Edit 3".into();
        let third = a
            .tick(t0 + Duration::from_secs(160), true, S, Some(&p))
            .unwrap()
            .unwrap();
        assert_eq!(
            third, first,
            "the first slot is reused; the other one still holds Edit 2"
        );
        assert_eq!(
            std::fs::read(&orig).unwrap(),
            b"ORIGINAL",
            "the project file is never touched"
        );
        assert!(first.starts_with(cfg.join("recovery")));
        assert_eq!(open_recovered(&third).unwrap().name, "Edit 3");
        assert_eq!(open_recovered(&second).unwrap().name, "Edit 2");
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn a_manual_save_and_a_clean_quit_remove_the_copies_a_crash_leaves_for_the_next_start() {
        let cfg = tmp("life");
        let t0 = Instant::now();
        // session 1 crashes: its copy stays
        let mut s1 = AutoSave::new(Some(&cfg));
        let mut p = project("Song");
        s1.note_baseline(&p);
        p.name = "Unsaved work".into();
        s1.tick(t0 + Duration::from_secs(60), true, S, Some(&p))
            .unwrap()
            .unwrap();
        // session 2 starts and finds it
        let s2 = AutoSave::new(Some(&cfg));
        let found = recoverable(&cfg, s2.session());
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].project_name.as_str(), found[0].project_id.as_str()),
            ("Unsaved work", "p1")
        );
        assert!(
            recoverable(&cfg, s1.session()).is_empty(),
            "a session does not offer its own copies"
        );
        // saving the project by hand makes the copy obsolete
        let mut s2 = s2;
        s2.note_manual_save(&p, &yamaar_project::write_project_string(&p));
        assert!(recoverable(&cfg, s2.session()).is_empty());
        // a clean quit removes this session's copies
        let mut s3 = AutoSave::new(Some(&cfg));
        s3.note_baseline(&project("A"));
        let mut q = project("A");
        q.name = "B".into();
        s3.tick(t0 + Duration::from_secs(60), true, S, Some(&q))
            .unwrap()
            .unwrap();
        s3.finish();
        assert!(recoverable(&cfg, "other").is_empty());
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn damaged_files_and_failures_are_handled_without_losing_the_good_copy() {
        let cfg = tmp("bad");
        let t0 = Instant::now();
        let mut s1 = AutoSave::new(Some(&cfg));
        let mut p = project("Song");
        s1.note_baseline(&p);
        p.name = "Good".into();
        let good = s1
            .tick(t0 + Duration::from_secs(60), true, S, Some(&p))
            .unwrap()
            .unwrap();
        let rec = cfg.join("recovery");
        std::fs::write(
            rec.join("zz-broken.yrec"),
            b"YAMAAR-RECOVERY 1\nnot a real file",
        )
        .unwrap();
        std::fs::write(rec.join("notes.txt"), b"unrelated").unwrap();
        let found = recoverable(&cfg, "later");
        assert_eq!(
            found.len(),
            1,
            "the broken file is skipped, the good one is offered"
        );
        assert!(
            rec.join("zz-broken.yrec").exists(),
            "and nothing is deleted behind the user's back"
        );
        assert!(open_recovered(&rec.join("zz-broken.yrec")).is_err());
        assert!(open_recovered(&cfg.join("missing.yrec")).is_err());
        // a folder that cannot be written reports the failure and keeps going
        let blocked = tmp("blocked");
        std::fs::create_dir_all(&blocked).unwrap();
        std::fs::write(
            blocked.join("recovery"),
            b"a file where the folder should be",
        )
        .unwrap();
        let mut s2 = AutoSave::new(Some(&blocked));
        s2.note_baseline(&project("A"));
        let mut q = project("A");
        q.name = "B".into();
        let r = s2
            .tick(t0 + Duration::from_secs(60), true, S, Some(&q))
            .unwrap();
        assert!(r.unwrap_err().starts_with("auto-save failed"));
        assert!(good.exists());
        // nowhere to write (no settings folder): never an error, never a file
        let mut s3 = AutoSave::new(None);
        assert!(s3
            .tick(t0 + Duration::from_secs(60), true, S, Some(&q))
            .is_none());
        let _ = std::fs::remove_dir_all(&cfg);
        let _ = std::fs::remove_dir_all(&blocked);
    }
}
