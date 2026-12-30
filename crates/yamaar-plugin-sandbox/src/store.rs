//! The persisted scan list (`<config dir>/plugin-scan.json`): per bundle its fingerprint, how its last scan ended, and the
//! classes found. A bundle whose scan crashed, hung, left early or sent invalid output (or was being scanned when the
//! application ended: `in_progress`) is a SUSPECT: it is not loaded again until its files change or the user asks.
//!
//! Two writers share the file: the **scanner** owns a bundle's result (`tag`, `detail`, fingerprint, classes, attempts) and
//! the **live host** owns `in_use`, the mark that says a program has the bundle loaded right now. They are separate fields on
//! purpose: when both wrote the same `tag`, whichever wrote last erased the other's mark, and a crash after that left no
//! suspect behind. Each writer changes only its own fields, under the lock, through [`Store::put_scan`] /
//! [`Store::set_in_use`].
//!
//! Writing is `yamaar_project::store::write_atomic` (temporary file next to the target, `sync_all`, `rename`, directory sync).
//! Verified on Linux with a concurrent-reader test (`tests/store_persistence.rs`); durability after power loss and every other
//! operating system are NOT VERIFIED. Writers take turns through `plugin-scan.json.lock`.
//! A file that cannot be read (damaged, cut, wrong format or version) is set aside as `plugin-scan.json.unreadable` and the
//! list starts empty; it never stops the application.

use crate::protocol::ClassRecord;
use std::path::{Path, PathBuf};
use yamaar_core::{Obj, Value};
use yamaar_project::json;

pub const FILE_NAME: &str = "plugin-scan.json";
pub const FORMAT: &str = "yamaar-plugin-scan";
pub const STORE_VERSION: f64 = 1.0;
/// A list file larger than this is not read.
pub const MAX_FILE_BYTES: u64 = 32 << 20;
pub const MAX_ENTRIES: usize = 20_000;

pub const TAG_OK: &str = "ok";
pub const TAG_LOAD_FAILED: &str = "load_failed";
pub const TAG_INVALID_METADATA: &str = "invalid_metadata";
pub const TAG_CRASHED: &str = "crashed";
pub const TAG_TIMED_OUT: &str = "timed_out";
pub const TAG_EXITED: &str = "exited";
pub const TAG_INVALID_OUTPUT: &str = "invalid_output";
pub const TAG_UNREAPED: &str = "unreaped";
pub const TAG_IN_PROGRESS: &str = "in_progress";
const KNOWN_TAGS: [&str; 9] = [
    TAG_OK,
    TAG_LOAD_FAILED,
    TAG_INVALID_METADATA,
    TAG_CRASHED,
    TAG_TIMED_OUT,
    TAG_EXITED,
    TAG_INVALID_OUTPUT,
    TAG_UNREAPED,
    TAG_IN_PROGRESS,
];

pub fn is_suspect_tag(tag: &str) -> bool {
    matches!(
        tag,
        TAG_CRASHED
            | TAG_TIMED_OUT
            | TAG_EXITED
            | TAG_INVALID_OUTPUT
            | TAG_UNREAPED
            | TAG_IN_PROGRESS
    )
}

/// A cheap summary of a bundle's files: if any file is added, removed, resized or touched, it changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fingerprint {
    pub files: u64,
    pub bytes: u64,
    /// Newest modification time, milliseconds since the Unix epoch.
    pub newest_ms: u64,
}

const MAX_FINGERPRINT_ENTRIES: usize = 20_000;

/// Fingerprint of a bundle (a folder tree, or a single file). `None` when it cannot be read.
pub fn fingerprint(path: &Path) -> Option<Fingerprint> {
    let mut fp = Fingerprint::default();
    let mut budget = MAX_FINGERPRINT_ENTRIES;
    add(path, &mut fp, &mut budget, 0)?;
    Some(fp)
}

fn add(p: &Path, fp: &mut Fingerprint, budget: &mut usize, depth: usize) -> Option<()> {
    let md = std::fs::symlink_metadata(p).ok()?;
    *budget = budget.checked_sub(1)?;
    if let Ok(t) = md.modified() {
        if let Ok(d) = t.duration_since(std::time::UNIX_EPOCH) {
            fp.newest_ms = fp.newest_ms.max(d.as_millis() as u64);
        }
    }
    if md.is_dir() && depth < 8 {
        let mut names: Vec<PathBuf> = std::fs::read_dir(p)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .collect();
        names.sort();
        for c in names {
            add(&c, fp, budget, depth + 1)?;
        }
    } else if md.is_file() {
        fp.files += 1;
        fp.bytes += md.len();
    }
    Some(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredClass {
    pub record: ClassRecord,
    /// "" (not validated), "passed", or "failed: <why>".
    pub validation: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub fingerprint: Fingerprint,
    pub tag: String,
    pub detail: String,
    /// How many scans of this bundle (with this fingerprint) were started.
    pub attempts: u32,
    /// A program has this bundle loaded right now (live plug-in hosting). Written and cleared by the host alone, never by a
    /// scan, so the two cannot erase each other. Still set at the next start = that program died inside plug-in code, so the
    /// bundle is a suspect until it is rescanned.
    pub in_use: bool,
    pub classes: Vec<StoredClass>,
}

impl Entry {
    pub fn is_suspect(&self) -> bool {
        is_suspect_tag(&self.tag) || self.in_use
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Store {
    pub entries: Vec<Entry>,
}

fn num(v: u64) -> Value {
    Value::Num(v as f64)
}

fn class_to_value(c: &StoredClass) -> Value {
    let mut o = Obj::new();
    o.set("name", c.record.name.as_str().into());
    o.set("vendor", c.record.vendor.as_str().into());
    o.set("version", c.record.version.as_str().into());
    o.set("subCategories", c.record.sub_categories.as_str().into());
    o.set("uid", c.record.uid.as_str().into());
    o.set("instrument", c.record.is_instrument.into());
    o.set("validation", c.validation.as_str().into());
    Value::Obj(o)
}

fn entry_to_value(e: &Entry) -> Value {
    let mut o = Obj::new();
    o.set("path", e.path.as_str().into());
    o.set("files", num(e.fingerprint.files));
    o.set("bytes", num(e.fingerprint.bytes));
    o.set("newestMs", num(e.fingerprint.newest_ms));
    o.set("status", e.tag.as_str().into());
    o.set("detail", e.detail.as_str().into());
    o.set("attempts", num(e.attempts as u64));
    o.set("inUse", e.in_use.into());
    o.set(
        "classes",
        Value::Arr(e.classes.iter().map(class_to_value).collect()),
    );
    Value::Obj(o)
}

fn text_of(o: &Obj, k: &str, max: usize) -> Option<String> {
    let s = o.get(k)?.as_str()?;
    (s.len() <= max).then(|| s.to_string())
}

fn whole(o: &Obj, k: &str) -> Option<u64> {
    let v = o.get(k)?.as_f64()?;
    (v >= 0.0 && v.fract() == 0.0 && v < 9.0e15).then_some(v as u64)
}

fn class_from_value(v: &Value) -> Option<StoredClass> {
    let o = v.as_obj()?;
    Some(StoredClass {
        record: ClassRecord {
            name: text_of(o, "name", 1024)?,
            vendor: text_of(o, "vendor", 1024)?,
            version: text_of(o, "version", 1024)?,
            sub_categories: text_of(o, "subCategories", 1024)?,
            uid: text_of(o, "uid", 64)?,
            is_instrument: o.get("instrument")?.as_bool()?,
        },
        validation: text_of(o, "validation", 1024)?,
    })
}

fn entry_from_value(v: &Value) -> Option<Entry> {
    let o = v.as_obj()?;
    let tag = text_of(o, "status", 64)?;
    if !KNOWN_TAGS.contains(&tag.as_str()) {
        return None;
    }
    let classes = o.get("classes")?.as_arr()?;
    if classes.len() > crate::protocol::MAX_CLASSES {
        return None;
    }
    Some(Entry {
        path: text_of(o, "path", crate::protocol::MAX_PATH)?,
        fingerprint: Fingerprint {
            files: whole(o, "files")?,
            bytes: whole(o, "bytes")?,
            newest_ms: whole(o, "newestMs")?,
        },
        tag,
        detail: text_of(o, "detail", 4096)?,
        attempts: whole(o, "attempts")?.min(u32::MAX as u64) as u32,
        // lists written before this field existed carry the mark as the tag `in_progress` instead; both still read as suspect
        in_use: o.get("inUse").and_then(|v| v.as_bool()).unwrap_or(false),
        classes: classes
            .iter()
            .map(class_from_value)
            .collect::<Option<Vec<_>>>()?,
    })
}

impl Store {
    pub fn to_json(&self) -> String {
        let mut o = Obj::new();
        o.set("format", FORMAT.into());
        o.set("version", Value::Num(STORE_VERSION));
        o.set(
            "bundles",
            Value::Arr(self.entries.iter().map(entry_to_value).collect()),
        );
        json::write(&Value::Obj(o), 1)
    }

    /// `Err` for text that is not a list of this format and version. Entries that are damaged on their own are skipped and
    /// counted in the second part.
    pub fn from_json(text: &str) -> Result<(Store, usize), String> {
        let v = json::parse(text, json::DEFAULT_MAX_DEPTH).map_err(|e| e.to_string())?;
        let o = v.as_obj().ok_or("the top level is not an object")?;
        if o.get("format").and_then(Value::as_str) != Some(FORMAT) {
            return Err("not a plug-in scan list".into());
        }
        if o.get("version").and_then(Value::as_f64) != Some(STORE_VERSION) {
            return Err("an unknown version of the plug-in scan list".into());
        }
        let list = o
            .get("bundles")
            .and_then(Value::as_arr)
            .ok_or("no bundle list")?;
        if list.len() > MAX_ENTRIES {
            return Err("too many entries".into());
        }
        let mut store = Store::default();
        let mut skipped = 0;
        for e in list {
            match entry_from_value(e) {
                Some(e) if !store.entries.iter().any(|x| x.path == e.path) => store.entries.push(e),
                _ => skipped += 1,
            }
        }
        Ok((store, skipped))
    }

    /// Reads `<dir>/plugin-scan.json`. A missing file is an empty list. An unreadable one is moved aside and gives an empty
    /// list plus a warning. Never fails.
    pub fn load(dir: &Path) -> (Store, Option<String>) {
        let path = dir.join(FILE_NAME);
        let md = match std::fs::metadata(&path) {
            Ok(m) => m,
            Err(_) => return (Store::default(), None),
        };
        let text = if md.len() > MAX_FILE_BYTES {
            Err("the file is too large".to_string())
        } else {
            std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|b| String::from_utf8(b).map_err(|_| "not UTF-8 text".to_string()))
        };
        match text.and_then(|t| Store::from_json(&t)) {
            Ok((s, 0)) => (s, None),
            Ok((s, n)) => (
                s,
                Some(format!(
                    "{n} damaged entries in {} were ignored",
                    path.display()
                )),
            ),
            Err(why) => {
                let aside = dir.join(format!("{FILE_NAME}.unreadable"));
                let moved = std::fs::rename(&path, &aside).is_ok();
                let note = if moved {
                    format!("; kept as {}", aside.display())
                } else {
                    String::new()
                };
                (
                    Store::default(),
                    Some(format!(
                        "{} could not be read ({why}); starting with an empty list{note}",
                        path.display()
                    )),
                )
            }
        }
    }

    /// Atomic replacement of `<dir>/plugin-scan.json`.
    pub fn save(&self, dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let (path, text) = (dir.join(FILE_NAME), self.to_json());
        let mut tries = 0;
        loop {
            match yamaar_project::store::write_atomic(&path, text.as_bytes()) {
                Ok(()) => return Ok(()),
                // Windows does not replace a file that another program reads at that moment; it soon has finished
                Err(_) if cfg!(windows) && tries < 50 => {
                    tries += 1;
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(e) => return Err(e.to_string()),
            }
        }
    }

    /// Applies one change on top of what is saved **now**, writes it and takes over the result. The scanner and the live
    /// host (its `in_progress` marks) both write this file, possibly from two programs; writing a copy read earlier would
    /// undo the other's change. Writers take turns through a lock file next to the list. If the saved list cannot be read,
    /// the copy in memory is what gets written (the unreadable file is set aside by `load`).
    pub fn update(&mut self, dir: &Path, change: impl FnOnce(&mut Store)) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let lock_path = dir.join(format!("{FILE_NAME}.lock"));
        let lock = std::fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)
            .and_then(|f| f.lock().map(|()| f))
            .map_err(|e| format!("{}: {e}", lock_path.display()))?;
        if std::fs::metadata(dir.join(FILE_NAME)).is_ok() {
            let (saved, note) = Store::load(dir);
            // a note with nothing read = the file was unreadable, not empty
            if note.is_none() || !saved.entries.is_empty() {
                *self = saved;
            }
        }
        change(self);
        let written = self.save(dir);
        drop(lock); // held until here
        written
    }

    pub fn find(&self, path: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.path == path)
    }

    pub fn upsert(&mut self, e: Entry) {
        match self.entries.iter_mut().find(|x| x.path == e.path) {
            Some(x) => *x = e,
            None => self.entries.push(e),
        }
    }

    pub fn remove(&mut self, path: &str) {
        self.entries.retain(|e| e.path != path);
    }

    /// The scanner's write: `e` with whatever live mark the file already carries, so a plug-in loaded while this bundle was
    /// being scanned does not lose it.
    pub fn put_scan(&mut self, e: Entry) {
        let in_use = self.find(&e.path).is_some_and(|x| x.in_use);
        self.upsert(Entry { in_use, ..e });
    }

    /// The scanner's removal (nothing was known about the bundle before): kept when a program has it loaded, because dropping
    /// the entry would drop that mark.
    pub fn forget_scan(&mut self, path: &str) {
        if !self.find(path).is_some_and(|e| e.in_use) {
            self.remove(path);
        }
    }

    /// The live host's write: sets or clears the mark and touches nothing else, so a scan result written meanwhile stays.
    /// `false` when the bundle is not in the list (nothing to mark).
    pub fn set_in_use(&mut self, path: &str, yes: bool) -> bool {
        match self.entries.iter_mut().find(|e| e.path == path) {
            Some(e) => {
                e.in_use = yes;
                true
            }
            None => false,
        }
    }

    /// Drops entries whose bundle no longer exists. Returns how many.
    pub fn prune_missing(&mut self) -> usize {
        let before = self.entries.len();
        self.entries
            .retain(|e| std::fs::symlink_metadata(&e.path).is_ok());
        before - self.entries.len()
    }

    pub fn suspects(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| e.is_suspect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class(i: usize) -> StoredClass {
        StoredClass {
            record: ClassRecord {
                name: format!("P{i}"),
                vendor: "V".into(),
                version: "1".into(),
                sub_categories: "Fx".into(),
                uid: "0123456789abcdef0123456789abcdef".into(),
                is_instrument: false,
            },
            validation: "passed".into(),
        }
    }

    pub(crate) fn entry(path: &str, tag: &str) -> Entry {
        Entry {
            path: path.into(),
            fingerprint: Fingerprint {
                files: 2,
                bytes: 100,
                newest_ms: 1_700_000_000_000,
            },
            tag: tag.into(),
            detail: "d".into(),
            attempts: 1,
            in_use: false,
            classes: vec![class(0), class(1)],
        }
    }

    #[test]
    fn json_round_trip() {
        let s = Store {
            entries: vec![entry("/a.vst3", TAG_OK), entry("/b.vst3", TAG_CRASHED)],
        };
        let (back, skipped) = Store::from_json(&s.to_json()).unwrap();
        assert_eq!((back, skipped), (s, 0));
    }

    #[test]
    fn foreign_wrong_version_and_damaged_entries() {
        assert!(Store::from_json("[]").is_err());
        assert!(Store::from_json("{\"format\":\"other\",\"version\":1,\"bundles\":[]}").is_err());
        assert!(Store::from_json(&format!(
            "{{\"format\":\"{FORMAT}\",\"version\":2,\"bundles\":[]}}"
        ))
        .is_err());
        let mut s = Store {
            entries: vec![entry("/a.vst3", TAG_OK)],
        };
        let good = s.to_json();
        let bad = good.replace("\"status\": \"ok\"", "\"status\": \"mystery\"");
        let (loaded, skipped) = Store::from_json(&bad).unwrap();
        assert_eq!((loaded.entries.len(), skipped), (0, 1));
        s.entries.push(entry("/a.vst3", TAG_OK)); // the same path twice: the second is ignored
        let (loaded, skipped) = Store::from_json(&s.to_json()).unwrap();
        assert_eq!((loaded.entries.len(), skipped), (1, 1));
    }

    #[test]
    fn suspect_tags() {
        for t in [
            TAG_CRASHED,
            TAG_TIMED_OUT,
            TAG_EXITED,
            TAG_INVALID_OUTPUT,
            TAG_UNREAPED,
            TAG_IN_PROGRESS,
        ] {
            assert!(is_suspect_tag(t), "{t}");
        }
        for t in [TAG_OK, TAG_LOAD_FAILED, TAG_INVALID_METADATA] {
            assert!(!is_suspect_tag(t), "{t}");
        }
    }

    fn fresh_dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("yamaar-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn writers_with_stale_copies_keep_each_others_entries() {
        let d = fresh_dir("merge");
        std::thread::scope(|s| {
            for w in 0..4 {
                let d = &d;
                s.spawn(move || {
                    let mut mine = Store::default(); // never re-read by itself
                    for i in 0..10 {
                        mine.update(d, |s| s.upsert(entry(&format!("/{w}/{i}"), TAG_OK)))
                            .unwrap();
                    }
                });
            }
        });
        let (all, note) = Store::load(&d);
        assert!(note.is_none(), "{note:?}");
        assert_eq!(all.entries.len(), 40);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_writer_waits_while_another_program_holds_the_lock() {
        let d = fresh_dir("lock");
        let other = std::fs::File::create(d.join(format!("{FILE_NAME}.lock"))).unwrap();
        other.lock().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let d2 = d.clone();
        let t = std::thread::spawn(move || {
            Store::default()
                .update(&d2, |s| s.upsert(entry("/a", TAG_OK)))
                .unwrap();
            tx.send(()).unwrap();
        });
        assert!(rx
            .recv_timeout(std::time::Duration::from_millis(300))
            .is_err());
        drop(other); // closing it is how `update` lets go as well
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        t.join().unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn an_unreadable_file_does_not_empty_the_list_in_memory() {
        let d = fresh_dir("damaged");
        let mut mine = Store::default();
        mine.update(&d, |s| s.upsert(entry("/kept", TAG_OK)))
            .unwrap();
        std::fs::write(d.join(FILE_NAME), b"not json").unwrap();
        mine.update(&d, |s| s.upsert(entry("/new", TAG_OK)))
            .unwrap();
        let (all, _) = Store::load(&d);
        assert!(
            all.find("/kept").is_some() && all.find("/new").is_some(),
            "{all:?}"
        );
        std::fs::remove_dir_all(&d).unwrap();
    }
}

#[cfg(test)]
mod live_mark_tests {
    use super::tests::entry;
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("yamaar-store-mark-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The race this field exists for: a plug-in is loaded while its bundle is being scanned. Both writers change the same
    /// entry, each through its own call, and neither erases the other.
    #[test]
    fn a_plugin_loaded_while_its_bundle_is_scanned_keeps_its_mark_and_the_scan_result() {
        let d = dir("race");
        // the scanner starts on the bundle
        let mut scanner = Store::default();
        scanner
            .update(&d, |s| {
                s.put_scan(entry("/a.vst3", TAG_IN_PROGRESS));
            })
            .unwrap();
        // the host loads a plug-in from it meanwhile (its own copy of the list, as another program would have)
        let mut host = Store::default();
        host.update(&d, |s| {
            assert!(s.set_in_use("/a.vst3", true));
        })
        .unwrap();
        // the scan finishes and writes its result
        scanner
            .update(&d, |s| {
                let mut done = entry("/a.vst3", TAG_OK);
                done.detail = "scanned".into();
                s.put_scan(done);
            })
            .unwrap();
        let (saved, note) = Store::load(&d);
        assert_eq!(note, None);
        let e = saved.find("/a.vst3").expect("the entry is there");
        assert_eq!(e.tag, TAG_OK, "the scan result must survive the mark");
        assert_eq!(e.detail, "scanned");
        assert!(
            e.in_use,
            "the mark must survive the scan result: without it a crash in the plug-in leaves no suspect"
        );
        assert!(
            e.is_suspect(),
            "a bundle held by a program counts as a suspect for anyone else"
        );
        // the host lets go: the scan's result stays and the bundle is usable again
        host.update(&d, |s| {
            s.set_in_use("/a.vst3", false);
        })
        .unwrap();
        let (saved, _) = Store::load(&d);
        let e = saved.find("/a.vst3").unwrap();
        assert!(!e.in_use && !e.is_suspect() && e.tag == TAG_OK);
    }

    #[test]
    fn a_scan_that_knows_nothing_about_a_bundle_does_not_drop_a_live_mark() {
        let mut s = Store {
            entries: vec![entry("/a.vst3", TAG_OK)],
        };
        assert!(s.set_in_use("/a.vst3", true));
        s.forget_scan("/a.vst3");
        assert!(
            s.find("/a.vst3").is_some(),
            "the mark would go with the entry"
        );
        s.set_in_use("/a.vst3", false);
        s.forget_scan("/a.vst3");
        assert!(s.find("/a.vst3").is_none(), "nothing holds it now");
    }

    #[test]
    fn a_mark_left_behind_by_a_dead_program_is_read_back_as_a_suspect() {
        let d = dir("left");
        let mut s = Store {
            entries: vec![entry("/a.vst3", TAG_OK), entry("/b.vst3", TAG_OK)],
        };
        s.update(&d, |s| {
            s.set_in_use("/a.vst3", true);
        })
        .unwrap();
        // nothing clears it: the program died inside plug-in code
        let (saved, _) = Store::load(&d);
        assert!(saved.find("/a.vst3").unwrap().is_suspect());
        assert!(
            !saved.find("/b.vst3").unwrap().is_suspect(),
            "only that bundle"
        );
        assert_eq!(saved.suspects().count(), 1);
    }

    /// Lists written before the mark had a field of its own carry it as the tag; they must still read as suspects.
    #[test]
    fn an_older_list_that_marks_with_the_tag_is_still_read_as_a_suspect() {
        let old = Store {
            entries: vec![entry("/a.vst3", TAG_IN_PROGRESS)],
        };
        let written = old.to_json();
        assert!(written.contains("inUse"), "the field is written");
        // the same list as a build before the field existed would have saved it
        let text: String = written
            .lines()
            .filter(|l| !l.contains("inUse"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!text.contains("inUse"), "the field is gone from this copy");
        let (back, skipped) = Store::from_json(&text).unwrap();
        assert_eq!(skipped, 0);
        let e = back.find("/a.vst3").unwrap();
        assert!(!e.in_use && e.is_suspect(), "{:?}", e.tag);
    }
}
