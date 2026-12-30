//! The CP09c gate (phase L): a plug-in class may be activated only if the scan list says it is safe to.
//!
//! The scan list (`plugin-scan.json`) is written by the CP09c worker-based scan. Here it is only read. Rules, in order:
//! * the class must be in the list (identity = the 32-hex class id);
//! * its bundle must not be a suspect (`in_progress`, crashed, timed out, ...) — suspects are never activated, they have to
//!   be rescanned first;
//! * the bundle must be unchanged since it was scanned (fingerprint);
//! * validation must have passed. `ValidationPolicy::AllowUnvalidated` accepts a class whose validation was not run (a
//!   development switch); a class whose validation *failed* is never accepted.
//!
//! While a bundle is activated in this process the saved list carries its `in_use` mark (cleared on a clean release), so an
//! application that dies inside plug-in code leaves a suspect behind for the next start. The mark is a field of its own, not
//! the entry's tag: a scan running at the same time writes the tag, and the two must not erase each other (`store`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use yamaar_plugin_sandbox::store::{
    fingerprint, is_suspect_tag, Entry, Fingerprint, Store, TAG_CRASHED, TAG_OK,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidationPolicy {
    /// Only classes whose worker validation passed (default).
    RequirePassed,
    /// Also classes that were listed but never validated. Failed validation is still refused.
    AllowUnvalidated,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValidationState {
    Passed,
    NotRun,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct CatalogClass {
    /// 32 lower-case hex digits.
    pub uid: String,
    pub name: String,
    pub vendor: String,
    pub is_instrument: bool,
    pub bundle: PathBuf,
    pub validation: ValidationState,
}

pub struct Catalog {
    store: Store,
    dir: Option<PathBuf>,
    pub policy: ValidationPolicy,
    /// Why the list could not be read as saved (damaged file ...), if so.
    pub load_note: Option<String>,
    /// Bundles activated in this process: path -> how many instances hold it. Our own mark on such a bundle is not a suspect.
    in_use: HashMap<String, u32>,
    /// Bundles recorded as crashed by [`mark_crashed`](Self::mark_crashed): path -> the tag and detail they had before, so a
    /// successful reactivation can undo it.
    crashed: HashMap<String, (String, String)>,
    /// Problems writing the list; drained by the registry into its messages.
    pub write_errors: Vec<String>,
    /// Class ids the user turned off in the plug-in manager (lower-case); the gate refuses them.
    disabled: std::collections::HashSet<String>,
}

impl Catalog {
    pub fn from_store(store: Store, dir: Option<PathBuf>, policy: ValidationPolicy) -> Catalog {
        Catalog {
            store,
            dir,
            policy,
            load_note: None,
            in_use: HashMap::new(),
            crashed: HashMap::new(),
            write_errors: Vec::new(),
            disabled: Default::default(),
        }
    }

    /// Sets the class ids the gate refuses ("disabled in the plug-in manager"). Instances that already exist are not touched.
    pub fn set_disabled(&mut self, uids: impl IntoIterator<Item = String>) {
        self.disabled = uids.into_iter().map(|u| u.to_ascii_lowercase()).collect();
    }

    /// Reads the saved scan list again (after a scan in the plug-in manager). A bundle this process holds keeps its mark, so
    /// the fresh scan result is taken over while the mark stays where it belongs.
    pub fn refresh(&mut self) {
        let Some(dir) = self.dir.clone() else { return };
        let (mut fresh, note) = Store::load(&dir);
        if note.is_some() {
            return; // an unreadable list never replaces a good one
        }
        for path in self.in_use.keys() {
            if !fresh.set_in_use(path, true) {
                if let Some(mine) = self.store.entries.iter().find(|e| &e.path == path).cloned() {
                    fresh.entries.push(Entry {
                        in_use: true,
                        ..mine
                    });
                }
            }
        }
        self.store = fresh;
        // a scan that settled a crashed bundle settles it here too
        let store = &self.store;
        self.crashed
            .retain(|k, _| store.find(k).is_some_and(|e| e.tag == TAG_CRASHED));
    }

    /// Bundles activated in this process (they are marked in the saved list and must not be rescanned meanwhile).
    pub fn in_use_bundles(&self) -> Vec<PathBuf> {
        self.in_use.keys().map(PathBuf::from).collect()
    }

    /// Reads `plugin-scan.json` from `dir`. A missing or damaged file gives an empty catalog (nothing can be activated)
    /// and a note, never a crash.
    pub fn load(dir: &Path, policy: ValidationPolicy) -> Catalog {
        let (store, note) = Store::load(dir);
        let mut c = Catalog::from_store(store, Some(dir.to_path_buf()), policy);
        c.load_note = note;
        c
    }

    pub fn empty() -> Catalog {
        Catalog::from_store(Store::default(), None, ValidationPolicy::RequirePassed)
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Every class of every non-suspect bundle.
    pub fn classes(&self) -> Vec<CatalogClass> {
        let mut v = Vec::new();
        for e in &self.store.entries {
            for c in &e.classes {
                v.push(CatalogClass {
                    uid: c.record.uid.to_ascii_lowercase(),
                    name: c.record.name.clone(),
                    vendor: c.record.vendor.clone(),
                    is_instrument: c.record.is_instrument,
                    bundle: PathBuf::from(&e.path),
                    validation: match c.validation.as_str() {
                        "passed" => ValidationState::Passed,
                        "" => ValidationState::NotRun,
                        other => ValidationState::Failed(
                            other.trim_start_matches("failed: ").to_string(),
                        ),
                    },
                });
            }
        }
        v
    }

    /// The gate. `Ok` = may be activated now.
    pub fn check(&self, uid: &str) -> Result<CatalogClass, String> {
        let uid = uid.to_ascii_lowercase();
        if self.disabled.contains(&uid) {
            return Err(format!(
                "plug-in class {uid} is disabled in the plug-in manager; enable it there to use it"
            ));
        }
        let Some(entry) = self.store.entries.iter().find(|e| {
            e.classes
                .iter()
                .any(|c| c.record.uid.eq_ignore_ascii_case(&uid))
        }) else {
            return Err(format!(
                "plug-in class {uid} is not in the scan list; scan it first (nothing is activated without a scan)"
            ));
        };
        // our own mark is not a suspect (the bundle is already running here); anything else in the entry still counts
        let ours = self.in_use.contains_key(&entry.path);
        let class = entry
            .classes
            .iter()
            .find(|c| c.record.uid.eq_ignore_ascii_case(&uid))
            .expect("found above");
        let suspect = if ours {
            is_suspect_tag(&entry.tag)
        } else {
            entry.is_suspect()
        };
        if suspect {
            let why = if entry.detail.is_empty() {
                entry.tag.clone()
            } else {
                format!("{}: {}", entry.tag, entry.detail)
            };
            return Err(format!(
                "{} is a suspect from the last scan or session ({why}); it is not activated until it is rescanned",
                entry.path
            ));
        }
        if entry.tag != TAG_OK {
            return Err(format!(
                "{} was not scanned successfully ({}: {}); it is not activated",
                entry.path, entry.tag, entry.detail
            ));
        }
        match fingerprint(Path::new(&entry.path)) {
            Some(fp) if fp == entry.fingerprint => {}
            Some(_) => {
                return Err(format!(
                    "{} changed since it was scanned; rescan it before use",
                    entry.path
                ))
            }
            None => return Err(format!("{} is missing from disk", entry.path)),
        }
        let validation = match class.validation.as_str() {
            "passed" => ValidationState::Passed,
            "" => ValidationState::NotRun,
            other => ValidationState::Failed(other.trim_start_matches("failed: ").to_string()),
        };
        match (&validation, self.policy) {
            (ValidationState::Failed(why), _) => {
                return Err(format!(
                    "{} failed validation: {why}; it is not activated",
                    class.record.name
                ))
            }
            (ValidationState::NotRun, ValidationPolicy::RequirePassed) => {
                return Err(format!(
                    "{} was listed but never validated; validate it first",
                    class.record.name
                ))
            }
            _ => {}
        }
        Ok(CatalogClass {
            uid,
            name: class.record.name.clone(),
            vendor: class.record.vendor.clone(),
            is_instrument: class.record.is_instrument,
            bundle: PathBuf::from(&entry.path),
            validation,
        })
    }

    /// Marks the bundle as in use in the saved list for as long as it is activated in this process. Only the mark is written,
    /// so a scan of the same bundle running meanwhile keeps its result.
    pub fn mark_in_use(&mut self, bundle: &Path) {
        let key = bundle.to_string_lossy().to_string();
        if let Some(n) = self.in_use.get_mut(&key) {
            *n += 1;
            return;
        }
        if self.store.find(&key).is_none() {
            return;
        }
        self.in_use.insert(key.clone(), 1);
        self.change_saved(|s| {
            s.set_in_use(&key, true);
        });
    }

    /// Undoes one [`mark_in_use`](Self::mark_in_use); the last release clears the mark and leaves everything else alone.
    pub fn release(&mut self, bundle: &Path) {
        let key = bundle.to_string_lossy().to_string();
        let Some(n) = self.in_use.get_mut(&key) else {
            return;
        };
        *n -= 1;
        if *n == 0 {
            self.in_use.remove(&key);
            self.change_saved(|s| {
                s.set_in_use(&key, false);
            });
        }
    }

    /// Records that plug-in code in this bundle brought its worker down (`detail` says when): the bundle becomes a suspect in
    /// the saved list, so the plug-in manager lists it under Problems and no new instance is made until it is rescanned or
    /// reactivated. The `in use` mark is a separate matter: other instances of the bundle may be running. No other bundle's
    /// entry is touched.
    pub fn mark_crashed(&mut self, bundle: &Path, detail: &str) {
        let key = bundle.to_string_lossy().to_string();
        let mut before = None;
        self.change_saved(|s| {
            if let Some(e) = s.entries.iter_mut().find(|e| e.path == key) {
                before = Some((e.tag.clone(), e.detail.clone()));
                e.tag = TAG_CRASHED.to_string();
                e.detail = detail.to_string();
            }
        });
        if let Some(b) = before {
            // a second crash keeps what was there before the first
            self.crashed.entry(key).or_insert(b);
        }
    }

    /// Undoes [`mark_crashed`](Self::mark_crashed) after the plug-in was brought back and works (Reactivate): the entry gets
    /// its old tag and detail back. A scan that has written its own result meanwhile keeps it. Nothing happens for a bundle
    /// that was not recorded as crashed by this process.
    pub fn clear_crashed(&mut self, bundle: &Path) {
        let key = bundle.to_string_lossy().to_string();
        let Some((tag, detail)) = self.crashed.remove(&key) else {
            return;
        };
        self.change_saved(|s| {
            if let Some(e) = s
                .entries
                .iter_mut()
                .find(|e| e.path == key && e.tag == TAG_CRASHED)
            {
                e.tag = tag;
                e.detail = detail;
            }
        });
    }

    /// True when this process recorded the bundle as crashed and has not cleared it.
    pub fn is_crashed(&self, bundle: &Path) -> bool {
        self.crashed
            .contains_key(&bundle.to_string_lossy().to_string())
    }

    /// True when the class is in a bundle that [`is_crashed`](Self::is_crashed).
    pub fn crashed_class(&self, uid: &str) -> bool {
        self.store.entries.iter().any(|e| {
            self.crashed.contains_key(&e.path)
                && e.classes
                    .iter()
                    .any(|c| c.record.uid.eq_ignore_ascii_case(uid))
        })
    }

    /// Whether the files of `bundle` are still the ones the list describes. `None` when the list does not know it.
    pub fn is_unchanged(&self, bundle: &Path) -> Option<bool> {
        let e = self.store.find(&bundle.to_string_lossy())?;
        Some(fingerprint(bundle).is_some_and(|f| f == e.fingerprint))
    }

    /// The fingerprint the list holds for `bundle`.
    pub fn listed_fingerprint(&self, bundle: &Path) -> Option<Fingerprint> {
        self.store
            .find(&bundle.to_string_lossy())
            .map(|e| e.fingerprint)
    }

    pub fn in_use_count(&self) -> usize {
        self.in_use.len()
    }

    /// Changes one entry of the saved list on top of what is on disk now (a scan may have written since it was read).
    fn change_saved(&mut self, f: impl FnOnce(&mut Store)) {
        match &self.dir {
            Some(d) => {
                if let Err(e) = self.store.update(d, f) {
                    self.write_errors
                        .push(format!("cannot write the scan list: {e}"));
                }
            }
            None => f(&mut self.store),
        }
    }
}
