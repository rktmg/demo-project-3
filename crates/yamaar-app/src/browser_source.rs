//! The Browser's file-system lists: Desktop, Samples, Packs, Files, folders opened in place (audio and MIDI files, folders
//! first), and the saved sample folders / Files roots (a small preferences file in the user's config folder).

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use yamaar_ui::browser::{category_of, BrowserItem, BrowserSource, Listing};

const MAX_SAMPLES: usize = 20000;

#[derive(Default, Clone)]
struct Prefs {
    samples: Vec<String>,
    roots: Vec<String>,
    /// kind, name, detail, key
    favs: Vec<(String, String, String, String)>,
    /// Recently opened or saved project files, newest first.
    recent: Vec<String>,
    /// The Projects library folder (C-b), if one has been chosen.
    library: Option<String>,
}

const MAX_RECENT: usize = 30;

#[derive(Default)]
struct Scan {
    samples: Vec<BrowserItem>,
    packs: Vec<BrowserItem>,
}

pub struct FsSource {
    pub home: PathBuf,
    config: Option<PathBuf>,
    prefs: RefCell<Prefs>,
    scan: RefCell<Option<Scan>>,
}

impl Default for FsSource {
    fn default() -> Self {
        Self::new()
    }
}

impl FsSource {
    /// Reads the saved folders from the config folder (`YAMAAR_CONFIG_DIR`, else the platform's usual place).
    pub fn new() -> FsSource {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_default();
        let config = std::env::var_os("YAMAAR_CONFIG_DIR")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("XDG_CONFIG_HOME").map(|d| PathBuf::from(d).join("YamAarStudio"))
            })
            .or_else(|| std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("YamAarStudio")))
            .or_else(|| {
                if home.as_os_str().is_empty() {
                    None
                } else {
                    Some(home.join(".config").join("YamAarStudio"))
                }
            });
        let mut s = FsSource {
            home,
            config,
            prefs: RefCell::new(Prefs::default()),
            scan: RefCell::new(None),
        };
        s.load();
        s
    }

    /// No config file at all (tests, screenshots).
    pub fn without_prefs(home: PathBuf) -> FsSource {
        FsSource {
            home,
            config: None,
            prefs: RefCell::new(Prefs::default()),
            scan: RefCell::new(None),
        }
    }

    fn file(&self) -> Option<PathBuf> {
        self.config.as_ref().map(|c| c.join("browser.txt"))
    }

    fn load(&mut self) {
        let Some(f) = self.file() else { return };
        let Ok(text) = std::fs::read_to_string(f) else {
            return;
        };
        let mut p = Prefs::default();
        for l in text.lines() {
            match l.split_once('\t') {
                Some(("S", v)) if !v.is_empty() => p.samples.push(v.to_string()),
                Some(("F", v)) if !v.is_empty() => p.roots.push(v.to_string()),
                Some(("R", v)) if !v.is_empty() && p.recent.len() < MAX_RECENT => {
                    p.recent.push(v.to_string())
                }
                Some(("L", v)) if !v.is_empty() => p.library = Some(v.to_string()),
                Some(("V", v)) => {
                    let f: Vec<&str> = v.splitn(4, '\t').collect();
                    if f.len() == 4 {
                        p.favs
                            .push((f[0].into(), f[1].into(), f[2].into(), f[3].into()));
                    }
                }
                _ => {}
            }
        }
        *self.prefs.borrow_mut() = p;
    }

    fn save(&self) {
        let Some(f) = self.file() else { return };
        let p = self.prefs.borrow();
        let mut t = String::new();
        for s in &p.samples {
            t.push_str(&format!("S\t{s}\n"));
        }
        for r in &p.roots {
            t.push_str(&format!("F\t{r}\n"));
        }
        for r in &p.recent {
            t.push_str(&format!("R\t{}\n", r.replace(['\t', '\n', '\r'], " ")));
        }
        if let Some(lib) = &p.library {
            t.push_str(&format!("L\t{}\n", lib.replace(['\t', '\n', '\r'], " ")));
        }
        for (k, n, d, key) in &p.favs {
            let c = |s: &str| s.replace(['\t', '\n', '\r'], " ");
            t.push_str(&format!("V\t{}\t{}\t{}\t{}\n", c(k), c(n), c(d), c(key)));
        }
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(f, t);
    }

    fn expand(&self, p: &str) -> PathBuf {
        match p.strip_prefix("~") {
            Some(rest) if rest.is_empty() || rest.starts_with('/') || rest.starts_with('\\') => {
                self.home.join(rest.trim_start_matches(['/', '\\']))
            }
            _ => PathBuf::from(p),
        }
    }

    /// Every audio file below the sample folders (not more than `MAX_SAMPLES`) and the packs: the first-level folders that hold audio.
    fn ensure_scan(&self) {
        if self.scan.borrow().is_some() {
            return;
        }
        let mut out = Scan::default();
        for root in &self.prefs.borrow().samples {
            let root = PathBuf::from(root);
            let mut stack = vec![root.clone()];
            let mut with_audio: Vec<(String, usize)> = Vec::new();
            while let Some(dir) = stack.pop() {
                let Ok(rd) = std::fs::read_dir(&dir) else {
                    continue;
                };
                for e in rd.flatten() {
                    let p = e.path();
                    if e.file_name().to_string_lossy().starts_with('.') {
                        continue;
                    }
                    if p.is_dir() {
                        stack.push(p);
                    } else if crate::assets::is_audio_ext(&p) && out.samples.len() < MAX_SAMPLES {
                        let first = p
                            .strip_prefix(&root)
                            .ok()
                            .and_then(|r| r.components().next())
                            .map(|c| root.join(c.as_os_str()));
                        if let Some(f) = first.filter(|f| f.is_dir()) {
                            let k = f.to_string_lossy().to_string();
                            match with_audio.iter_mut().find(|(n, _)| *n == k) {
                                Some(x) => x.1 += 1,
                                None => with_audio.push((k, 1)),
                            }
                        }
                        out.samples
                            .push(sample_item(&p, e.metadata().map_or(0, |m| m.len())));
                    }
                }
            }
            for (k, n) in with_audio {
                let name = Path::new(&k)
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| k.clone());
                out.packs.push(BrowserItem::new(
                    "pack",
                    &name,
                    &format!("Pack  -  {n} audio files"),
                    &k,
                ));
            }
        }
        out.samples.sort_by_key(|a| a.name.to_lowercase());
        out.packs.sort_by_key(|a| a.name.to_lowercase());
        *self.scan.borrow_mut() = Some(out);
    }
}

fn size_text(b: u64) -> String {
    if b < 1024 {
        format!("{b} B")
    } else if b < 1024 * 1024 {
        format!("{} KB", b / 1024)
    } else {
        format!("{:.1} MB", b as f64 / 1048576.0)
    }
}

fn is_midi(p: &Path) -> bool {
    matches!(
        p.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("mid" | "midi")
    )
}

fn sample_item(p: &Path, size: u64) -> BrowserItem {
    let name = p
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_uppercase();
    BrowserItem::new(
        "sample",
        &name,
        &format!("{ext}  {}", size_text(size)),
        &p.to_string_lossy(),
    )
}

/// `browser::listFolder`: folders and supported files, folders first, then by name (hidden entries skipped).
pub fn list_dir(dir: &Path) -> Option<Vec<BrowserItem>> {
    let rd = std::fs::read_dir(dir).ok()?;
    let mut out: Vec<BrowserItem> = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let key = p.to_string_lossy().to_string();
        if p.is_dir() {
            out.push(BrowserItem::new("folder", &name, "Folder", &key));
        } else if crate::assets::is_audio_ext(&p) {
            out.push(sample_item(&p, e.metadata().map_or(0, |m| m.len())));
        } else if is_midi(&p) {
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_uppercase();
            out.push(BrowserItem::new(
                "file",
                &name,
                &format!("{ext}  {}", size_text(e.metadata().map_or(0, |m| m.len()))),
                &key,
            ));
        }
    }
    out.sort_by(|a, b| {
        let (fa, fb) = (a.kind == "folder", b.kind == "folder");
        fb.cmp(&fa)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Some(out)
}

fn listing(items: Vec<BrowserItem>, empty: &str) -> Listing {
    let hint = if items.is_empty() {
        empty.to_string()
    } else {
        String::new()
    };
    Listing { items, hint }
}

impl BrowserSource for FsSource {
    fn list(&self, section: usize, folder: Option<&str>) -> Option<Listing> {
        if let Some(f) = folder {
            return Some(match list_dir(Path::new(f)) {
                None => Listing {
                    items: Vec::new(),
                    hint: "This folder cannot be read (missing, or no permission).".into(),
                },
                Some(items) => listing(
                    items,
                    "Nothing to show here: only folders, audio and MIDI files are listed.",
                ),
            });
        }
        match section {
            4 => {
                let roots = self.prefs.borrow().samples.clone();
                if roots.is_empty() {
                    return Some(Listing {
                        items: Vec::new(),
                        hint:
                            "No sample folders yet. Open Browser Settings and add a sample folder."
                                .into(),
                    });
                }
                // the Samples tree: each sample folder is a top-level folder that opens in place, showing its own
                // sub-folders and audio (read on demand, like Files), never a flat index of every file
                let mut items: Vec<BrowserItem> = roots
                    .iter()
                    .map(|r| {
                        let p = PathBuf::from(r);
                        let name = p
                            .file_name()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| r.clone());
                        if p.is_dir() {
                            BrowserItem::new("folder", &name, "Sample folder", r)
                        } else {
                            // gone (or no longer a folder): an unavailable row that only says so, never a file to import
                            let detail = if p.exists() {
                                "Not a folder - remove it in Browser Settings"
                            } else {
                                "Missing folder - remove it in Browser Settings"
                            };
                            BrowserItem::new("missing", &name, detail, r)
                        }
                    })
                    .collect();
                items.sort_by_key(|i| i.name.to_lowercase());
                Some(listing(items, "No sample folders yet."))
            }
            5 => {
                if self.prefs.borrow().samples.is_empty() {
                    return Some(Listing { items: Vec::new(), hint: "No sample folders yet. Packs are the sub-folders of your sample folders that hold audio.".into() });
                }
                self.ensure_scan();
                let items = self
                    .scan
                    .borrow()
                    .as_ref()
                    .map(|s| s.packs.clone())
                    .unwrap_or_default();
                Some(listing(
                    items,
                    "No packs found: a pack is a folder with audio inside a sample folder.",
                ))
            }
            6 => Some(match list_dir(&self.home.join("Desktop")) {
                None => Listing {
                    items: Vec::new(),
                    hint: "The Desktop cannot be read (missing, or no permission).".into(),
                },
                Some(items) => listing(
                    items,
                    "Nothing to show here: only folders, audio and MIDI files are listed.",
                ),
            }),
            7 => {
                let mut items = Vec::new();
                if self.prefs.borrow().roots.is_empty() {
                    // nothing added yet: start at the user's own folders, like the file browser of a new install
                    for (n, d) in [
                        ("Home", self.home.clone()),
                        ("Desktop", self.home.join("Desktop")),
                        ("Documents", self.home.join("Documents")),
                        ("Music", self.home.join("Music")),
                    ] {
                        if d.is_dir() {
                            items.push(BrowserItem::new(
                                "folder",
                                n,
                                "Folder",
                                &d.to_string_lossy(),
                            ));
                        }
                    }
                }
                for r in &self.prefs.borrow().roots {
                    let p = PathBuf::from(r);
                    let name = p
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| r.clone());
                    items.push(if p.is_dir() {
                        BrowserItem::new("folder", &name, "Folder", r)
                    } else if p.is_file() {
                        if crate::assets::is_audio_ext(&p) {
                            sample_item(&p, p.metadata().map_or(0, |m| m.len()))
                        } else {
                            BrowserItem::new("file", &name, "File", r)
                        }
                    } else {
                        BrowserItem::new(
                            "file",
                            &name,
                            "Not found - remove it in Browser Settings",
                            r,
                        )
                    });
                }
                Some(listing(
                    items,
                    "Add the folders and files you work with in Browser Settings.",
                ))
            }
            _ => None,
        }
    }

    fn audio_seconds(&self, key: &str) -> Option<f64> {
        let i = crate::assets::audio_info(Path::new(key)).ok()?;
        Some(i.frames as f64 / i.sample_rate.max(1) as f64)
    }

    fn prewarm_audio(&self, key: &str) {
        let p = Path::new(key);
        if p.is_absolute() {
            crate::assets::prewarm_audio_info(p);
        }
    }

    fn audio_pending(&self, key: &str) -> bool {
        let p = Path::new(key);
        p.is_absolute() && crate::assets::audio_info_pending(p)
    }

    fn audio_info(&self, key: &str) -> Option<yamaar_ui::browser::AudioFileInfo> {
        let i = crate::assets::audio_info(Path::new(key)).ok()?;
        Some(yamaar_ui::browser::AudioFileInfo {
            sample_rate: i.sample_rate as f64,
            channels: i.channels as i64,
            frames: i.frames as u64,
        })
    }

    fn read_midi(&self, key: &str) -> Result<Vec<yamaar_ui::browser::MidiPart>, String> {
        let name = Path::new(key)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(key);
        let bytes = std::fs::read(key).map_err(|e| format!("{name}: {e}"))?;
        let parts = yamaar_midi::read_smf(&bytes, name)?;
        Ok(parts
            .into_iter()
            .map(|p| yamaar_ui::browser::MidiPart {
                name: p.name,
                end: p.end,
                notes: p
                    .notes
                    .iter()
                    .map(|n| (n.pitch as i32, n.velocity as f32 / 127.0, n.start, n.length))
                    .collect(),
            })
            .collect())
    }

    fn sample_folders(&self) -> Vec<String> {
        self.prefs.borrow().samples.clone()
    }

    fn all_categories(&self, section: usize) -> Vec<String> {
        if section != 4 || self.prefs.borrow().samples.is_empty() {
            return Vec::new();
        }
        // the folders the samples sit in, from the cached scan: the same rule the tree's rows use (`category_of`)
        self.ensure_scan();
        let mut cats: Vec<String> = self
            .scan
            .borrow()
            .as_ref()
            .map(|s| {
                s.samples
                    .iter()
                    .map(category_of)
                    .filter(|c| !c.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        cats.sort_by_key(|c| c.to_lowercase());
        cats.dedup();
        cats
    }

    fn sample_files(&self) -> Vec<BrowserItem> {
        if self.prefs.borrow().samples.is_empty() {
            return Vec::new();
        }
        self.ensure_scan();
        self.scan
            .borrow()
            .as_ref()
            .map(|s| s.samples.clone())
            .unwrap_or_default()
    }

    fn roots(&self) -> Vec<String> {
        self.prefs.borrow().roots.clone()
    }

    /// Home, Desktop, Documents and Music (when they exist) and the roots the user added, for the Files breadcrumb.
    fn places(&self) -> Vec<(String, String)> {
        let mut v = Vec::new();
        if !self.home.as_os_str().is_empty() {
            for (n, d) in [
                ("Home", self.home.clone()),
                ("Desktop", self.home.join("Desktop")),
                ("Documents", self.home.join("Documents")),
                ("Music", self.home.join("Music")),
            ] {
                if d.is_dir() {
                    v.push((n.to_string(), d.to_string_lossy().to_string()));
                }
            }
        }
        for r in &self.prefs.borrow().roots {
            let p = PathBuf::from(r);
            let name = p
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| r.clone());
            v.push((name, r.clone()));
        }
        v
    }

    fn add_folder(&self, path: &str, files: bool) -> Result<String, String> {
        let t = path.trim();
        if t.is_empty() {
            return Err("Type a folder path first.".into());
        }
        let p = self.expand(t);
        let ok = if files { p.exists() } else { p.is_dir() };
        if !ok {
            return Err(format!("{} was not found.", p.display()));
        }
        let key = p.to_string_lossy().to_string();
        {
            let mut pr = self.prefs.borrow_mut();
            let list = if files {
                &mut pr.roots
            } else {
                &mut pr.samples
            };
            if list.contains(&key) {
                return Err("It is already in the list.".into());
            }
            list.push(key.clone());
        }
        *self.scan.borrow_mut() = None;
        self.save();
        Ok(if files {
            format!("Added {key} to Files.")
        } else {
            format!("Added sample folder {key}.")
        })
    }

    fn recent_projects(&self) -> Vec<BrowserItem> {
        // copies left by a crashed run come first: they hold work that was never saved
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        let recovered: Vec<BrowserItem> = self
            .config
            .as_deref()
            .map(crate::autosave::recoverable_by_earlier_runs)
            .unwrap_or_default()
            .into_iter()
            .map(|r| {
                let mins = (now - r.saved_at_ms).max(0) / 60_000;
                let when = match mins {
                    0 => "just now".to_string(),
                    1..=59 => format!("{mins} min ago"),
                    60..=2879 => format!("{} h ago", mins / 60),
                    _ => format!("{} days ago", mins / 1440),
                };
                BrowserItem::new(
                    "project",
                    &format!("Recovered: {}", r.project_name),
                    &format!("auto-saved {when}; opens as an unsaved copy"),
                    &r.path.to_string_lossy(),
                )
            })
            .collect();
        let recent: Vec<String> = self.prefs.borrow().recent.clone();
        let listed = recent.iter().map(|path| {
            let p = Path::new(path);
            let name = p
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| path.clone());
            let detail = if p.is_file() {
                p.parent()
                    .map(|d| d.to_string_lossy().to_string())
                    .unwrap_or_default()
            } else {
                "File not found".to_string()
            };
            BrowserItem::new("project", &name, &detail, path)
        });
        // history only: copies left by a crashed run, then the projects opened or saved here, in the order they were
        // opened. The other projects of their folders are discovery and come from `discovered_projects`.
        recovered.into_iter().chain(listed).collect()
    }

    fn discovered_projects(&self) -> Vec<BrowserItem> {
        let recent: Vec<String> = self.prefs.borrow().recent.clone();
        let mut found = unlisted_projects(&recent);
        if let Some(lib) = self.prefs.borrow().library.clone() {
            let already: std::collections::HashSet<String> = recent
                .iter()
                .cloned()
                .chain(found.iter().map(|it| it.key.clone()))
                .collect();
            found.extend(library_projects(&lib, &already));
        }
        found
    }

    fn library_root(&self) -> Option<String> {
        self.prefs.borrow().library.clone()
    }

    fn set_library_root(&self, path: Option<&str>) {
        {
            let mut p = self.prefs.borrow_mut();
            p.library = path.filter(|s| !s.is_empty()).map(str::to_string);
        }
        *self.scan.borrow_mut() = None;
        self.save();
    }

    fn note_recent(&self, path: &str) {
        {
            let mut p = self.prefs.borrow_mut();
            p.recent.retain(|r| r != path);
            p.recent.insert(0, path.to_string());
            p.recent.truncate(MAX_RECENT);
        }
        self.save();
    }

    fn forget_recent(&self, path: &str) {
        {
            let mut p = self.prefs.borrow_mut();
            p.recent.retain(|r| r != path);
        }
        self.save();
    }

    fn rename_project(&self, path: &str, new_name: &str) -> Result<String, String> {
        rename_project_file(Path::new(path), new_name)
    }

    fn duplicate_project(&self, path: &str, new_name: &str) -> Result<String, String> {
        duplicate_project_file(Path::new(path), new_name)
    }

    fn duplicate_open_project(
        &self,
        project: &yamaar_model::Project,
        path: &str,
        new_name: &str,
    ) -> Result<String, String> {
        duplicate_open_project_file(project, Path::new(path), new_name)
    }

    fn delete_project(&self, path: &str) -> Result<(), String> {
        delete_project_file(Path::new(path))
    }

    fn favorites(&self) -> Vec<BrowserItem> {
        self.prefs
            .borrow()
            .favs
            .iter()
            .map(|(k, n, d, key)| {
                let missing = matches!(
                    k.as_str(),
                    "sample" | "recording" | "file" | "folder" | "pack"
                ) && !Path::new(key).exists();
                BrowserItem::new(k, n, if missing { "File not found" } else { d }, key)
            })
            .collect()
    }

    fn set_favorite(&self, it: &BrowserItem, on: bool) {
        {
            let mut p = self.prefs.borrow_mut();
            p.favs
                .retain(|(k, _, _, key)| !(k == &it.kind && key == &it.key));
            if on {
                p.favs.push((
                    it.kind.clone(),
                    it.name.clone(),
                    it.detail.clone(),
                    it.key.clone(),
                ));
            }
        }
        self.save();
    }

    fn remove_folder(&self, path: &str, files: bool) {
        {
            let mut pr = self.prefs.borrow_mut();
            let list = if files {
                &mut pr.roots
            } else {
                &mut pr.samples
            };
            list.retain(|p| p != path);
        }
        *self.scan.borrow_mut() = None;
        self.save();
    }

    fn rescan(&self) {
        *self.scan.borrow_mut() = None;
    }
}

/// The extension a real saved project file has (`studio_shell::PROJECT_EXT`); a recovered copy uses a different one
/// (`autosave::EXT`, "yrec") and is never renamed, duplicated or deleted through these.
const PROJECT_EXT: &str = crate::gui::studio_shell::PROJECT_EXT;

/// `path` with `suffix` appended to its whole file name (`<path>.bak`), matching `yamaar_project::store`'s own
/// (private) helper of the same name and the same convention.
fn with_suffix(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

/// JUCE `ProjectStore::cleanName`: trimmed, single line, at most 80 characters. Used for both the name stored inside
/// the project and (sanitised further by `safe_file_stem`) the file it is saved to.
fn clean_project_name(name: &str) -> String {
    let single_line: String = name
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    single_line.trim().chars().take(80).collect()
}

/// A cleaned name made safe as a bare file name (no directory separators, so it can never name a path outside the
/// project's own folder): characters invalid in a Windows or Unix file name become spaces, and leading / trailing
/// dots are dropped (so a name of only dots, such as ".." typed as a "rename", can never collapse to a parent-folder
/// reference). An empty result (nothing left after cleaning) falls back to "Project" rather than naming no file.
fn safe_file_stem(name: &str) -> String {
    const INVALID: &[char] = &['/', '\\', ':', '*', '?', '"', '<', '>', '|', '\0'];
    let cleaned: String = name
        .chars()
        .map(|c| {
            if INVALID.contains(&c) || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    if trimmed.is_empty() {
        "Project".to_string()
    } else {
        trimmed.to_string()
    }
}

/// The path `stem.<ext>` beside `path` (same folder, `path`'s own extension, or `PROJECT_EXT` if it has none).
fn sibling_project_path(path: &Path, stem: &str) -> Result<PathBuf, String> {
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .ok_or_else(|| "The project has no folder to work in.".to_string())?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or(PROJECT_EXT);
    Ok(dir.join(format!("{stem}.{ext}")))
}

/// Renames the saved project at `path` to `new_name`: JUCE's `ProjectStore::rename` only changes the name stored
/// inside the project file and keeps writing to the same id-named file. This host has no id-based store - a project
/// is the file the user chose - so the equivalent is renaming that file (and its `.bak`, if any) to match, besides
/// updating the name stored inside it. Never overwrites another existing file; `path` is untouched on any error.
fn rename_project_file(path: &Path, new_name: &str) -> Result<String, String> {
    let clean = clean_project_name(new_name);
    if clean.is_empty() {
        return Err("The name cannot be empty. Nothing was renamed.".into());
    }
    let bytes =
        fs::read(path).map_err(|e| format!("Could not read \"{}\": {e}", path.display()))?;
    let mut project = yamaar_project::read_project_bytes(&bytes)
        .map_err(|e| format!("Could not read \"{}\": {e}", path.display()))?;
    if project.name == clean {
        return Ok(path.to_string_lossy().to_string()); // already this name: nothing to rename
    }
    let dest = sibling_project_path(path, &safe_file_stem(&clean))?;
    if dest != path && dest.exists() {
        return Err(format!(
            "A project named \"{clean}\" already exists here. Nothing was renamed."
        ));
    }
    project.name = clean;
    let text = yamaar_project::write_project_string(&project);
    yamaar_project::store::write_atomic(&dest, text.as_bytes())
        .map_err(|e| format!("Could not write the renamed project: {e}"))?;
    if dest != path {
        let old_bak = with_suffix(path, ".bak");
        if old_bak.exists() {
            let _ = fs::rename(&old_bak, with_suffix(&dest, ".bak")); // best effort: losing the backup is not fatal
        }
        if let Err(e) = fs::remove_file(path) {
            return Err(format!(
                "Renamed to \"{}\", but the old file at \"{}\" could not be removed: {e}",
                dest.display(),
                path.display()
            ));
        }
    }
    Ok(dest.to_string_lossy().to_string())
}

/// A new, likely-unique id for a duplicated project (this host's `id` field is a plain string with no central
/// registry, unlike JUCE's id-based store, so a time-based value is enough to tell copies apart).
fn fresh_project_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("dup-{nanos:x}")
}

/// Common tail of duplicating a project, from disk or from the live in-memory document: validates `new_name`, picks
/// a destination beside `path` that does not already exist, gives `project` a fresh id and that name, and writes it
/// atomically (a temporary file, then a rename), so a failure midway leaves no partial file at the destination.
fn write_project_copy(
    mut project: yamaar_model::Project,
    path: &Path,
    new_name: &str,
) -> Result<String, String> {
    let clean = clean_project_name(new_name);
    if clean.is_empty() {
        return Err("The name cannot be empty. Nothing was duplicated.".into());
    }
    let dest = sibling_project_path(path, &safe_file_stem(&clean))?;
    if dest.exists() {
        return Err(format!(
            "A project named \"{clean}\" already exists here. Nothing was duplicated."
        ));
    }
    project.name = clean;
    project.id = fresh_project_id();
    let text = yamaar_project::write_project_string(&project);
    yamaar_project::store::write_atomic(&dest, text.as_bytes())
        .map_err(|e| format!("Could not write the duplicate: {e}"))?;
    Ok(dest.to_string_lossy().to_string())
}

/// Writes an independent copy of the saved project at `path` beside it, with `new_name`'s own name and a fresh id
/// (JUCE `ProjectStore::duplicate`). Audio files are referenced by path, so nothing audio is copied - only the
/// project file itself. Reads the file from disk, so this is for a project that is not the open one (see
/// `duplicate_open_project_file`, which instead copies the live, possibly unsaved, document).
fn duplicate_project_file(path: &Path, new_name: &str) -> Result<String, String> {
    let bytes =
        fs::read(path).map_err(|e| format!("Could not read \"{}\": {e}", path.display()))?;
    let project = yamaar_project::read_project_bytes(&bytes)
        .map_err(|e| format!("Could not read \"{}\": {e}", path.display()))?;
    write_project_copy(project, path, new_name)
}

/// Writes an independent copy of `project` - the live, authoritative document, which may hold edits not yet saved -
/// beside `path` (JUCE `ProjectStore::saveCopy`, used when duplicating the project that is currently open: "includes
/// unsaved edits"). The open project itself is left exactly as it is; this only ever writes a new file.
fn duplicate_open_project_file(
    project: &yamaar_model::Project,
    path: &Path,
    new_name: &str,
) -> Result<String, String> {
    write_project_copy(project.clone(), path, new_name)
}

/// Deletes the saved project at `path`: its own file and its `.bak`, nothing else (JUCE `ProjectStore::remove`).
/// Refuses anything that is not a `.yamaarproject` file, as a last safeguard against deleting the wrong thing.
fn delete_project_file(path: &Path) -> Result<(), String> {
    if path.extension().and_then(|e| e.to_str()) != Some(PROJECT_EXT) {
        return Err("Refusing to delete: not a project file.".into());
    }
    if !path.is_file() {
        return Err(format!("\"{}\" no longer exists.", path.display()));
    }
    fs::remove_file(path).map_err(|e| format!("Could not delete \"{}\": {e}", path.display()))?;
    let bak = with_suffix(path, ".bak");
    if bak.exists() {
        let _ = fs::remove_file(&bak); // best effort: the project file itself is already gone either way
    }
    Ok(())
}

/// The project files in the folders of the recently opened projects that are not in the recent list, newest first by
/// modification time (the original's order for the saved projects it does not list as recent). Only the folders of the
/// listed projects are read, one level deep, and at most `MAX_RECENT` are returned.
fn unlisted_projects(recent: &[String]) -> Vec<BrowserItem> {
    let mut dirs: Vec<PathBuf> = recent
        .iter()
        .filter_map(|p| Path::new(p).parent().map(Path::to_path_buf))
        .filter(|d| d.is_dir())
        .collect();
    dirs.sort();
    dirs.dedup();
    let listed: Vec<&Path> = recent.iter().map(Path::new).collect();
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let is_project = path.extension().is_some_and(|e| e == "yamaarproject");
            if !is_project || !path.is_file() || listed.contains(&path.as_path()) {
                continue;
            }
            if let Ok(modified) = entry.metadata().and_then(|m| m.modified()) {
                found.push((modified, path));
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found
        .into_iter()
        .take(MAX_RECENT)
        .map(|(_, path)| {
            let name = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let detail = path
                .parent()
                .map(|d| d.to_string_lossy().to_string())
                .unwrap_or_default();
            BrowserItem::new("project", &name, &detail, &path.to_string_lossy())
        })
        .collect()
}

/// The project files directly inside the Projects library folder (C-b), newest first by modification time, excluding
/// any path already in `exclude` (the recent list and the sibling-folder discovery). Non-recursive and metadata only:
/// file names and timestamps, never file contents, and never a subfolder, so nothing outside the chosen folder is
/// touched and no private file in it is read. A missing or unreadable folder gives an empty list, never an error.
fn library_projects(
    library: &str,
    exclude: &std::collections::HashSet<String>,
) -> Vec<BrowserItem> {
    let dir = Path::new(library);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let is_project = path.extension().is_some_and(|e| e == "yamaarproject");
        if !is_project || !path.is_file() || exclude.contains(&path.to_string_lossy().to_string()) {
            continue;
        }
        if let Ok(modified) = entry.metadata().and_then(|m| m.modified()) {
            found.push((modified, path));
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found
        .into_iter()
        .take(MAX_RECENT)
        .map(|(_, path)| {
            let name = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let detail = path
                .parent()
                .map(|d| d.to_string_lossy().to_string())
                .unwrap_or_default();
            BrowserItem::new("project", &name, &detail, &path.to_string_lossy())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("yamaar-bs-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn with_config(home: PathBuf, cfg: PathBuf) -> FsSource {
        let mut s = FsSource {
            home,
            config: Some(cfg),
            prefs: RefCell::new(Prefs::default()),
            scan: RefCell::new(None),
        };
        s.load();
        s
    }

    #[test]
    fn recent_projects_are_newest_first_unique_capped_and_survive_a_restart() {
        let home = temp("rhome");
        let cfg = temp("rcfg");
        let s = with_config(home.clone(), cfg.clone());
        assert!(s.recent_projects().is_empty());
        let a = home.join("a.yamaarproject");
        std::fs::write(&a, "x").unwrap();
        s.note_recent(&a.to_string_lossy());
        s.note_recent("/nowhere/b.yamaarproject");
        s.note_recent(&a.to_string_lossy()); // again: moves to the front, no duplicate
        let r = s.recent_projects();
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].name.as_str(), r[0].kind.as_str()), ("a", "project"));
        assert_eq!(r[0].detail, home.to_string_lossy());
        assert_eq!(r[1].detail, "File not found");
        for i in 0..30 {
            s.note_recent(&format!("/x/{i}.yamaarproject"));
        }
        assert_eq!(s.recent_projects().len(), MAX_RECENT);
        // a new source on the same settings folder reads the same list
        let s2 = with_config(home, cfg.clone());
        assert_eq!(s2.recent_projects().len(), MAX_RECENT);
        assert_eq!(s2.recent_projects()[0].key, "/x/29.yamaarproject");
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn recent_history_and_discovered_projects_are_separate_lists() {
        let home = temp("ohome");
        let cfg = temp("ocfg");
        let s = with_config(home.clone(), cfg.clone());
        let write_at = |name: &str, days_ago: u64| {
            let p = home.join(name);
            std::fs::write(&p, "x").unwrap();
            let when =
                std::time::SystemTime::now() - std::time::Duration::from_secs(days_ago * 86_400);
            std::fs::File::options()
                .write(true)
                .open(&p)
                .unwrap()
                .set_modified(when)
                .unwrap();
            p
        };
        let a = write_at("a.yamaarproject", 0);
        let b = write_at("b.yamaarproject", 1);
        let old = write_at("old.yamaarproject", 30);
        let new = write_at("new.yamaarproject", 2);
        std::fs::write(home.join("notes.txt"), "not a project").unwrap();
        // opened in this order: b first, then a, so a is the newest recent project
        s.note_recent(&b.to_string_lossy());
        s.note_recent(&a.to_string_lossy());
        // Browser Recent: history only, in the order opened; siblings in the same folder are never in it
        let recent: Vec<String> = s.recent_projects().into_iter().map(|i| i.key).collect();
        assert_eq!(
            recent,
            [
                a.to_string_lossy().to_string(),
                b.to_string_lossy().to_string()
            ],
            "the recent list holds only what was opened or saved here"
        );
        // discovery: the other projects of the same folders, newest modified first, never the recent ones
        let found: Vec<String> = s.discovered_projects().into_iter().map(|i| i.key).collect();
        assert_eq!(
            found,
            [
                new.to_string_lossy().to_string(),
                old.to_string_lossy().to_string()
            ],
            "the rest by modification time, without the recent projects"
        );
        // no key is in both lists
        assert!(found.iter().all(|k| !recent.contains(k)));
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn a_library_folder_persists_and_is_discovered_without_touching_browser_recent() {
        let home = temp("lhome");
        let lib = temp("llib");
        let cfg = temp("lcfg");
        let s = with_config(home.clone(), cfg.clone());
        assert_eq!(s.library_root(), None);

        let in_lib = lib.join("studio.yamaarproject");
        std::fs::write(&in_lib, "x").unwrap();
        std::fs::create_dir_all(lib.join("subfolder")).unwrap();
        std::fs::write(lib.join("subfolder").join("nested.yamaarproject"), "x").unwrap();
        std::fs::write(lib.join("notes.txt"), "not a project").unwrap();

        s.set_library_root(Some(&lib.to_string_lossy()));
        assert_eq!(s.library_root(), Some(lib.to_string_lossy().to_string()));

        // discovered on the Dashboard, by metadata only (never read as a project), one level deep
        let found: Vec<String> = s.discovered_projects().into_iter().map(|i| i.key).collect();
        assert_eq!(
            found,
            [in_lib.to_string_lossy().to_string()],
            "the library's own project only, not its subfolder or its other files"
        );

        // never in Browser Recent
        assert!(s.recent_projects().is_empty());

        // persists across a restart
        let s2 = with_config(home.clone(), cfg.clone());
        assert_eq!(s2.library_root(), Some(lib.to_string_lossy().to_string()));

        // a project already opened from the library is not duplicated in discovery
        s2.note_recent(&in_lib.to_string_lossy());
        let found2: Vec<String> = s2
            .discovered_projects()
            .into_iter()
            .map(|i| i.key)
            .collect();
        assert!(!found2.contains(&in_lib.to_string_lossy().to_string()));

        // clearing it removes it from discovery and from the saved file
        s2.set_library_root(None);
        assert_eq!(s2.library_root(), None);
        let s3 = with_config(home, cfg.clone());
        assert_eq!(s3.library_root(), None);
        let _ = std::fs::remove_dir_all(&cfg);
        let _ = std::fs::remove_dir_all(&lib);
    }

    #[test]
    fn a_missing_library_folder_gives_an_empty_list_not_an_error() {
        let home = temp("mhome");
        let cfg = temp("mcfg");
        let s = with_config(home, cfg.clone());
        s.set_library_root(Some("/does/not/exist/anywhere"));
        assert_eq!(s.discovered_projects(), Vec::new());
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn files_starts_at_the_users_own_folders_until_something_is_added() {
        let home = temp("fhome");
        std::fs::create_dir_all(home.join("Music")).unwrap();
        let s = FsSource::without_prefs(home.clone());
        let l = s.list(7, None).unwrap();
        let names: Vec<_> = l.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["Home", "Music"]);
        assert!(l.items.iter().all(|i| i.is_folder()));
        s.prefs
            .borrow_mut()
            .roots
            .push(home.join("Music").to_string_lossy().to_string());
        let names: Vec<_> = s
            .list(7, None)
            .unwrap()
            .items
            .iter()
            .map(|i| i.name.clone())
            .collect();
        assert_eq!(
            names,
            ["Music"],
            "once a folder is added only the added ones are listed"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Writes a real, readable project file at `path` (`yamaar_project::read_project_bytes` must accept it), unlike
    /// the dummy "x" content the listing-only tests above use.
    fn write_real_project(path: &Path, id: &str, name: &str) {
        let p = yamaar_model::Project::new(id, name);
        std::fs::write(path, yamaar_project::write_project_string(&p)).unwrap();
    }

    fn read_back(path: &Path) -> yamaar_model::Project {
        let bytes = std::fs::read(path).unwrap();
        yamaar_project::read_project_bytes(&bytes).unwrap()
    }

    #[test]
    fn renaming_a_project_updates_the_name_moves_the_file_and_its_backup() {
        let home = temp("ren-ok");
        let old = home.join("Song.yamaarproject");
        write_real_project(&old, "id-1", "Song");
        std::fs::write(with_suffix(&old, ".bak"), "old backup").unwrap();
        let cfg = temp("ren-ok-cfg");
        let s = with_config(home.clone(), cfg.clone());

        let new_path = s
            .rename_project(&old.to_string_lossy(), "New Song")
            .unwrap();
        let new_path = PathBuf::from(new_path);
        assert_eq!(new_path, home.join("New Song.yamaarproject"));
        assert!(!old.exists(), "the old file is gone");
        assert!(!with_suffix(&old, ".bak").exists(), "its backup moved too");
        assert!(with_suffix(&new_path, ".bak").exists());
        let reread = read_back(&new_path);
        assert_eq!(reread.name, "New Song");
        assert_eq!(reread.id, "id-1", "renaming never changes the project's id");
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn renaming_to_an_empty_or_unchanged_name_is_rejected_or_a_no_op() {
        let home = temp("ren-empty");
        let old = home.join("Song.yamaarproject");
        write_real_project(&old, "id-1", "Song");
        let cfg = temp("ren-empty-cfg");
        let s = with_config(home.clone(), cfg.clone());
        assert!(s
            .rename_project(&old.to_string_lossy(), "   ")
            .unwrap_err()
            .contains("cannot be empty"));
        assert!(old.exists(), "nothing was touched");
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn renaming_never_overwrites_an_existing_project() {
        let home = temp("ren-collide");
        let old = home.join("Song.yamaarproject");
        let other = home.join("Other.yamaarproject");
        write_real_project(&old, "id-1", "Song");
        write_real_project(&other, "id-2", "Other");
        let cfg = temp("ren-collide-cfg");
        let s = with_config(home.clone(), cfg.clone());
        let err = s
            .rename_project(&old.to_string_lossy(), "Other")
            .unwrap_err();
        assert!(err.contains("already exists"), "{err}");
        assert!(old.exists(), "the original is untouched");
        assert_eq!(
            read_back(&other).name,
            "Other",
            "the other project is untouched"
        );
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn renaming_a_missing_file_fails_without_panicking() {
        let home = temp("ren-missing");
        let cfg = temp("ren-missing-cfg");
        let s = with_config(home.clone(), cfg.clone());
        let err = s
            .rename_project(&home.join("gone.yamaarproject").to_string_lossy(), "New")
            .unwrap_err();
        assert!(!err.is_empty());
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn duplicating_a_project_makes_an_independent_file_with_a_fresh_id() {
        let home = temp("dup-ok");
        let original = home.join("Song.yamaarproject");
        write_real_project(&original, "id-1", "Song");
        let cfg = temp("dup-ok-cfg");
        let s = with_config(home.clone(), cfg.clone());

        let copy_path = s
            .duplicate_project(&original.to_string_lossy(), "Song copy")
            .unwrap();
        let copy_path = PathBuf::from(copy_path);
        assert_eq!(copy_path, home.join("Song copy.yamaarproject"));
        assert!(original.exists(), "the original is untouched");
        assert_eq!(read_back(&original).id, "id-1");
        let copy = read_back(&copy_path);
        assert_eq!(copy.name, "Song copy");
        assert_ne!(copy.id, "id-1", "the duplicate gets its own id");
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn duplicating_never_overwrites_an_existing_project() {
        let home = temp("dup-collide");
        let original = home.join("Song.yamaarproject");
        let other = home.join("Other.yamaarproject");
        write_real_project(&original, "id-1", "Song");
        write_real_project(&other, "id-2", "Other");
        let cfg = temp("dup-collide-cfg");
        let s = with_config(home.clone(), cfg.clone());
        let err = s
            .duplicate_project(&original.to_string_lossy(), "Other")
            .unwrap_err();
        assert!(err.contains("already exists"), "{err}");
        assert_eq!(
            read_back(&other).id,
            "id-2",
            "the other project is untouched"
        );
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn duplicating_the_open_project_copies_the_live_document_not_the_stale_disk_file() {
        let home = temp("dup-open");
        let original = home.join("Song.yamaarproject");
        write_real_project(&original, "id-1", "Song"); // what is on disk: no unsaved edits reflected
        let cfg = temp("dup-open-cfg");
        let s = with_config(home.clone(), cfg.clone());

        // the "live" document has an edit (an extra track) that was never saved to `original`
        let mut live = read_back(&original);
        live.tracks.push(yamaar_model::Track::new(
            99,
            "Unsaved track",
            yamaar_model::TrackKind::Audio,
        ));
        assert_ne!(live.tracks.len(), read_back(&original).tracks.len());

        let copy_path = s
            .duplicate_open_project(&live, &original.to_string_lossy(), "Song copy")
            .unwrap();
        let copy = read_back(&PathBuf::from(copy_path));
        assert_eq!(
            copy.tracks.len(),
            live.tracks.len(),
            "the copy includes the unsaved edit, unlike a copy read from disk"
        );
        assert_ne!(copy.id, "id-1");
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn deleting_a_project_removes_its_file_and_backup_only() {
        let home = temp("del-ok");
        let target = home.join("Song.yamaarproject");
        let other = home.join("Other.yamaarproject");
        write_real_project(&target, "id-1", "Song");
        write_real_project(&other, "id-2", "Other");
        std::fs::write(with_suffix(&target, ".bak"), "backup").unwrap();
        let cfg = temp("del-ok-cfg");
        let s = with_config(home.clone(), cfg.clone());

        s.delete_project(&target.to_string_lossy()).unwrap();
        assert!(!target.exists());
        assert!(!with_suffix(&target, ".bak").exists());
        assert!(other.exists(), "an unrelated project is never touched");
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn deleting_a_non_project_file_is_refused() {
        let home = temp("del-wrong-ext");
        let not_a_project = home.join("notes.txt");
        std::fs::write(&not_a_project, "hello").unwrap();
        let cfg = temp("del-wrong-ext-cfg");
        let s = with_config(home.clone(), cfg.clone());
        let err = s
            .delete_project(&not_a_project.to_string_lossy())
            .unwrap_err();
        assert!(!err.is_empty());
        assert!(not_a_project.exists(), "refused, so nothing was deleted");
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn deleting_a_missing_file_fails_without_panicking() {
        let home = temp("del-missing");
        let cfg = temp("del-missing-cfg");
        let s = with_config(home.clone(), cfg.clone());
        let err = s
            .delete_project(&home.join("gone.yamaarproject").to_string_lossy())
            .unwrap_err();
        assert!(!err.is_empty());
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn forget_recent_drops_a_path_and_ignores_one_it_never_had() {
        let home = temp("forget");
        let cfg = temp("forget-cfg");
        let s = with_config(home.clone(), cfg.clone());
        let a = home.join("a.yamaarproject");
        std::fs::write(&a, "x").unwrap();
        s.note_recent(&a.to_string_lossy());
        assert_eq!(s.recent_projects().len(), 1);
        s.forget_recent("/never/seen.yamaarproject"); // no error, no effect
        assert_eq!(s.recent_projects().len(), 1);
        s.forget_recent(&a.to_string_lossy());
        assert!(s.recent_projects().is_empty());
        let _ = std::fs::remove_dir_all(&cfg);
    }
}
