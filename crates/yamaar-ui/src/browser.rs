//! The sidebar Browser (`BrowserPanel`): accordion categories, the open category's list (rows of 38 px with the section
//! colour, folders that open in place), search, selection and the drag source description. The data comes from a
//! [`BrowserSource`] supplied by the host (the file system lives outside this crate); this module is plain data and layout.

use yamaar_gfx::Rect;

pub const ROW_H: f32 = 38.0;

/// Half the width of a folder's disclosure triangle (the `s6` of the row drawing).
pub const DISCLOSURE_HALF: f32 = 3.5;

/// Where a tree branch line stops for a child row.
/// A folder's branch stops short of its disclosure triangle so the triangle is never crossed by the line;
/// any other row's branch runs to just before its icon.
pub fn branch_end(triangle_x: f32, icon_x: f32, folder: bool) -> f32 {
    if folder {
        triangle_x - DISCLOSURE_HALF - 2.0
    } else {
        icon_x - 3.0
    }
}

/// One parent folder in the visible tree and the rows of its direct children.
/// Row indices refer to the `rows` slice the links were computed from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeLinks {
    pub parent: usize,
    /// Direct children in list order; the last one closes the vertical connector.
    pub children: Vec<usize>,
}

/// Works out which visible rows hang under which folder, for the tree connector lines.
///
/// A row's parent is the nearest earlier folder whose depth is exactly one less.
/// Headers end every block. Folders with no visible children get no entry, so a
/// collapsed folder draws nothing.
pub fn tree_links(rows: &[BrowserItem]) -> Vec<TreeLinks> {
    let mut links: Vec<TreeLinks> = Vec::new();
    // Ancestor stack indexed by depth: (row index, position in `links`).
    let mut ancestors: Vec<(usize, usize)> = Vec::new();
    for (k, it) in rows.iter().enumerate() {
        if it.kind == "header" {
            ancestors.clear();
            continue;
        }
        let d = it.depth as usize;
        // Rows at this depth or deeper end the previous sibling block.
        ancestors.truncate(d);
        if d > 0 && ancestors.len() == d {
            let (_, link) = ancestors[d - 1];
            links[link].children.push(k);
        }
        if it.is_folder() && ancestors.len() == d {
            links.push(TreeLinks {
                parent: k,
                children: Vec::new(),
            });
            ancestors.push((k, links.len() - 1));
        }
    }
    links.retain(|l| !l.children.is_empty());
    links
}
pub const CHIP_H: f32 = 30.0;
pub const CHIP_GAP: f32 = 1.0;
pub const SECTIONS: usize = 12;
pub const SETTINGS: usize = 11;

/// One row of a category list. `kind`: "sample" "folder" "file" "builtin" "plugin" "template" "demo" "project" "action" "header".
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserItem {
    pub kind: String,
    pub name: String,
    pub detail: String,
    /// File path, plug-in identifier ... (two items with the same key are the same resource).
    pub key: String,
    pub depth: u8,
    pub favorite: bool,
    /// While searching: the folders that hold the row, as "Drums / Kicks" (empty otherwise). Drawn after the detail.
    pub context: String,
}

impl BrowserItem {
    pub fn new(kind: &str, name: &str, detail: &str, key: &str) -> BrowserItem {
        BrowserItem {
            kind: kind.into(),
            name: name.into(),
            detail: detail.into(),
            key: key.into(),
            depth: 0,
            favorite: false,
            context: String::new(),
        }
    }
    /// A row that opens in place: a real folder, a sample pack, or a virtual group (a plug-in vendor or the built-ins).
    pub fn is_folder(&self) -> bool {
        self.kind == "folder" || self.kind == "pack" || self.kind == "group"
    }
    /// `favoritable`: what carries a star.
    pub fn favoritable(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "sample"
                | "recording"
                | "file"
                | "folder"
                | "pack"
                | "template"
                | "demo"
                | "project"
                | "plugin"
        )
    }
    /// `isPlayable`: an audio file.
    pub fn is_audio(&self) -> bool {
        self.kind == "sample" || self.kind == "recording"
    }
    /// The drag description of `dragDescriptionAt`: "file:<path>" for audio, "plugin:<kind>|<name>" for built-ins.
    pub fn drag_description(&self) -> Option<String> {
        if self.is_audio() {
            Some(format!("file:{}", self.key))
        } else if self.kind == "file" {
            Some(format!("file:{}", self.key))
        } else if self.kind == "unassigned" {
            Some(self.key.clone())
        } else if self.kind == "builtin" && self.key != "builtin:synth" {
            Some(format!(
                "plugin:{}|{}",
                self.key.split_once(':').map_or("", |s| s.1),
                self.name
            ))
        } else if self.kind == "plugin" {
            // an installed, hosted plug-in: dragged onto a track or a Mixer insert slot, where the host loads it
            Some(format!("hosted:{}|{}", self.key, self.name))
        } else {
            None
        }
    }
}

/// What a category lists, plus the hint shown when it is empty.
#[derive(Clone, Debug, Default)]
pub struct Listing {
    pub items: Vec<BrowserItem>,
    pub hint: String,
}

/// What the host knows about an audio file (the facts a project asset records).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioFileInfo {
    pub sample_rate: f64,
    pub channels: i64,
    pub frames: u64,
}

/// Where the lists come from. `folder`: `Some(path)` lists that folder's children (a folder opened in place).
pub trait BrowserSource {
    /// `None`: the host has nothing special for this category (the built-in list is used).
    fn list(&self, section: usize, folder: Option<&str>) -> Option<Listing>;
    /// Length of an audio file in seconds, when it can be read.
    fn audio_seconds(&self, _key: &str) -> Option<f64> {
        None
    }
    /// Rate, channel count and length of an audio file, when it can be read (`None`: missing or not audio). A sample channel
    /// (ADR-0016) is only added for a file the host can describe, so a missing file is refused up front, not played as silence.
    fn audio_info(&self, _key: &str) -> Option<AudioFileInfo> {
        None
    }
    /// Asks the host to work out this file's audio metadata in the background, so [`audio_seconds`](Self::audio_seconds) and
    /// [`audio_info`](Self::audio_info) answer at once when a drag reaches the timeline. A compressed file has to be decoded
    /// before its length is known, and that must not happen while the interface is waiting. Never blocks and never reports:
    /// the host starts one job per file at most and the answer is simply ready, or not yet. The default does nothing.
    fn prewarm_audio(&self, _key: &str) {}
    /// True while the host is still working out the metadata of this file in the background.
    fn audio_pending(&self, _key: &str) -> bool {
        false
    }
    /// The sample folders (Browser Settings) and the roots listed under Files.
    fn sample_folders(&self) -> Vec<String> {
        Vec::new()
    }
    /// Every audio file in the sample folders, flat (the Dashboard's Samples page lists these; the Browser's Samples
    /// category is a tree of the folders instead).
    fn sample_files(&self) -> Vec<BrowserItem> {
        Vec::new()
    }
    /// Every category of a section with a category filter, whatever is expanded: for Samples the folders the samples
    /// sit in, for Instruments and Effects the built-in and plug-in categories.
    fn all_categories(&self, _section: usize) -> Vec<String> {
        Vec::new()
    }
    fn roots(&self) -> Vec<String> {
        Vec::new()
    }
    /// Well-known places for the Files breadcrumb: (label, path), e.g. Home, Desktop, Documents, Music and the added roots.
    fn places(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    /// `files`: add to Files instead of the sample folders. Returns a message for the status line.
    fn add_folder(&self, _path: &str, _files: bool) -> Result<String, String> {
        Err("This build cannot store folders.".into())
    }
    fn remove_folder(&self, _path: &str, _files: bool) {}
    /// Forgets what the folders were last scanned to hold, so the next listing reads them again (JUCE `rescan`).
    fn rescan(&self) {}
    /// The favourites, as rows of the Favorites category.
    fn favorites(&self) -> Vec<BrowserItem> {
        Vec::new()
    }
    fn set_favorite(&self, _item: &BrowserItem, _on: bool) {}
    /// The recently opened or saved project files, newest first, as "project" rows keyed by their path. Only history:
    /// recovered copies and the projects that were opened or saved here. Nothing discovered on disk is added.
    fn recent_projects(&self) -> Vec<BrowserItem> {
        Vec::new()
    }
    /// The other project files found in the folders of the recent projects, newest first. Discovery, not history: the
    /// Dashboard lists these after the recent ones; the Browser's Recent section never does.
    fn discovered_projects(&self) -> Vec<BrowserItem> {
        Vec::new()
    }
    /// A project file was opened or saved: remember it as the newest recent project.
    fn note_recent(&self, _path: &str) {}
    /// A project file no longer exists under this path (renamed or deleted): drop it from the recent list, if it is
    /// there. Does nothing if it is not (never an error).
    fn forget_recent(&self, _path: &str) {}
    /// Gives the saved project at `path` a new name: JUCE `ProjectStore::rename` changes the name stored inside the
    /// project file and keeps its own file where it is; this host has no id-based store of its own; it addresses a
    /// project by the file the user chose, so the equivalent here is renaming that file (and its `.bak`, if any) to
    /// match the new name, besides updating the name stored inside it. Never overwrites another existing file. On
    /// success, returns the project's new path (which the caller adds to the recent list in place of the old one).
    fn rename_project(&self, _path: &str, _new_name: &str) -> Result<String, String> {
        Err("Renaming a project is not available in this build.".into())
    }
    /// Writes an independent copy of the saved project at `path`, with `new_name`'s own name and a fresh id, beside
    /// the original (JUCE `ProjectStore::duplicate`: "writes a brand-new project with a fresh id and the given
    /// name; never overwrites an existing file"). Audio files are referenced by path, so nothing audio is copied -
    /// only the project file itself. On success, returns the copy's path (which the caller adds to the recent list).
    fn duplicate_project(&self, _path: &str, _new_name: &str) -> Result<String, String> {
        Err("Duplicating a project is not available in this build.".into())
    }
    /// Same, but for the project that is currently open: `project` is the live, authoritative document (which may
    /// hold edits not yet saved), so the copy gets them too (JUCE `ProjectStore::saveCopy`). `path` only says where
    /// to put the copy (the open project's own file, or its would-be file if it has never been saved); the open
    /// project is never read back from disk here, and it is left exactly as it is.
    fn duplicate_open_project(
        &self,
        _project: &yamaar_model::Project,
        _path: &str,
        _new_name: &str,
    ) -> Result<String, String> {
        Err("Duplicating a project is not available in this build.".into())
    }
    /// Deletes the saved project at `path`: its own file and its `.bak`, nothing else (JUCE `ProjectStore::remove`).
    /// The caller must already have the user's confirmation and must never call this for the open project.
    fn delete_project(&self, _path: &str) -> Result<(), String> {
        Err("Deleting a project is not available in this build.".into())
    }
    /// The persisted Projects library folder (C-b), if the user has chosen one. `None` when none is set, which is the
    /// default: without a library, discovery stays limited to the folders of recent projects (`discovered_projects`).
    fn library_root(&self) -> Option<String> {
        None
    }
    /// Sets or clears (`None`) the Projects library folder.
    fn set_library_root(&self, _path: Option<&str>) {}
    /// A MIDI file's parts (one per track with notes) for the import.
    fn read_midi(&self, _key: &str) -> Result<Vec<MidiPart>, String> {
        Err("MIDI import is not available in this build.".into())
    }
}

/// One track of a MIDI file: name, notes `(pitch, velocity 0..1, start, length)` in beats.
#[derive(Clone, Debug, PartialEq)]
pub struct MidiPart {
    pub name: String,
    pub notes: Vec<(i32, f32, f64, f64)>,
    pub end: f64,
}

/// The lists that need no file system: built-in instruments and effects, the demo project, and the empty-state hints.
pub struct StaticSource {
    pub project_name: String,
    pub track_count: usize,
    /// Installed third-party plug-ins that can be used: (row, is an instrument, vendor), listed under Instruments / Effects
    /// in one folder per vendor (an empty vendor is "Unknown vendor").
    pub plugins: Vec<(BrowserItem, bool, String)>,
    /// The Unassigned Content Area: the clips that belong to no track (rows of kind "unassigned", key `unassigned:<clip id>`).
    pub unassigned: Vec<BrowserItem>,
}

/// The virtual group key prefix of Instruments (2) and Effects (3): `group:<section>:builtin` and
/// `group:<section>:vendor:<vendor>`. `Composite` serves these keys itself; no host ever sees them as paths.
pub const GROUP_PREFIX: &str = "group:";
/// The key of the heading over the clips without a track.
pub const UNASSIGNED_HEADER: &str = "header:Unassigned content";

impl StaticSource {
    /// The built-in instruments (section 2) or effects (section 3), as the Browser lists them.
    fn builtins(section: usize) -> Vec<BrowserItem> {
        match section {
            2 => vec![BrowserItem::new(
                "builtin",
                "Nebula Synth",
                "YamAar built-in instrument  -  every MIDI track plays it",
                "builtin:synth",
            )],
            3 => [
                ("Parametric EQ", "EQ", 1),
                ("Compressor", "Dynamics", 2),
                ("Reverb", "Reverb", 3),
                ("Delay", "Delay", 4),
                ("YamAar Tune", "Pitch Correction", 6),
            ]
            .iter()
            .map(|(n, t, k)| {
                BrowserItem::new(
                    "builtin",
                    n,
                    &format!("YamAar built-in  -  {t}"),
                    &format!("builtin:{k}"),
                )
            })
            .collect(),
            _ => Vec::new(),
        }
    }

    /// The plug-ins of Instruments (`instrument == true`) or Effects, one vendor group each, sorted by vendor name.
    fn vendor_groups(&self, section: usize) -> Vec<BrowserItem> {
        let mut vendors: Vec<String> = self
            .plugins
            .iter()
            .filter(|p| p.1 == (section == 2))
            .map(|p| p.2.clone())
            .collect();
        // named vendors first, A to Z; plug-ins with no vendor last, in their own "Unknown vendor" group
        vendors.sort_by_key(|v| (v.is_empty(), v.to_lowercase()));
        vendors.dedup();
        vendors
            .into_iter()
            .map(|v| {
                let count = self
                    .plugins
                    .iter()
                    .filter(|p| p.1 == (section == 2) && p.2 == v)
                    .count();
                let name = if v.is_empty() {
                    "Unknown vendor".to_string()
                } else {
                    v.clone()
                };
                BrowserItem::new(
                    "group",
                    &name,
                    &format!("{count} plug-in{}", if count == 1 { "" } else { "s" }),
                    &format!("{GROUP_PREFIX}{section}:vendor:{v}"),
                )
            })
            .collect()
    }

    /// The rows inside one virtual group of Instruments / Effects, or `None` when `key` is not such a group.
    pub fn group_children(&self, key: &str) -> Option<Vec<BrowserItem>> {
        let rest = key.strip_prefix(GROUP_PREFIX)?;
        let (sec, id) = rest.split_once(':')?;
        let section: usize = sec.parse().ok()?;
        if id == "builtin" {
            return Some(Self::builtins(section));
        }
        let vendor = id.strip_prefix("vendor:")?;
        Some(
            self.plugins
                .iter()
                .filter(|p| p.1 == (section == 2) && p.2 == vendor)
                .map(|p| p.0.clone())
                .collect(),
        )
    }

    /// The categories of Instruments (2) or Effects (3): every built-in and every installed plug-in, not only the groups open.
    pub fn all_categories(&self, section: usize) -> Vec<String> {
        let mut items = Self::builtins(section);
        items.extend(
            self.plugins
                .iter()
                .filter(|p| p.1 == (section == 2))
                .map(|p| p.0.clone()),
        );
        let mut cats: Vec<String> = items
            .iter()
            .map(category_of)
            .filter(|c| !c.is_empty())
            .collect();
        cats.sort_by_key(|c| c.to_lowercase());
        cats.dedup();
        cats
    }

    pub fn listing(&self, section: usize) -> Listing {
        let mut items = Vec::new();
        let mut hint = String::new();
        match section {
            0 => {
                items.push(BrowserItem::new("header", "Current project", "", "header:Current project"));
                items.push(BrowserItem::new("project", &self.project_name, &format!("Open  -  {} tracks", self.track_count), "current"));
                items.push(BrowserItem::new("header", "Get started", "", "header:Get started"));
                items.push(BrowserItem::new("action", "Add a sample folder", "Samples and Packs list the audio inside your sample folders", "addsamplefolder"));
            }
            1 => hint = "No favorites yet. Click the star next to a sample, plugin, pack, template or project.".into(),
            2 | 3 => {
                items.push(BrowserItem::new(
                    "group",
                    "Built-in",
                    &format!("YamAar built-in {}  -  {} items", if section == 2 { "instruments" } else { "effects" }, Self::builtins(section).len()),
                    &format!("{GROUP_PREFIX}{section}:builtin"),
                ));
                items.extend(self.vendor_groups(section));
                hint = if section == 2 {
                    "Scan for plug-ins in Dashboard Settings > Plugin Management: installed instruments are listed here.".into()
                } else {
                    "Scan for plug-ins in Dashboard Settings > Plugin Management: installed effects are listed here.".into()
                };
            }
            4 => hint = "No sample folders yet. Open Browser Settings and add a sample folder.".into(),
            5 => hint = "No sample folders yet. Packs are the sub-folders of your sample folders that hold audio.".into(),
            6 => hint = "The Desktop cannot be read (missing, or no permission).".into(),
            7 => hint = "Add the folders and files you work with: Add Folder / Add File.".into(),
            8 => {
                for (n, d, c) in [
                    ("Empty Project", "A clean start: only the Master track.", "Master track"),
                    ("Beat Making", "Beat Station drum kit with a starting beat and a fill, a pattern track, a drum bus with compression and a bass track.", "5 Beat Station channels, 2 patterns, pattern track, Drum Bus (compressor), Bass (MIDI)"),
                    ("Music Production", "A full song layout: a drums folder, bass, keys and lead MIDI tracks, vocals, and reverb / delay returns with sends.", "Drums folder (3 audio), Bass / Keys / Lead (MIDI), Vocals, Reverb + Delay returns"),
                    ("Recording", "Four audio tracks on inputs 1 to 4, ready to arm and record, with the metronome on and a one bar count-in.", "4 audio tracks (inputs 1-4), metronome, count-in"),
                    ("Mixing and Mastering", "Eight audio tracks with EQ and compressor inserts, a drum bus folder, a reverb return and a master chain.", "8 audio tracks (EQ + compressor), Drum Bus, Reverb return, Master EQ + compressor"),
                    ("MIDI Production", "Four MIDI tracks with four-bar clips, the metronome on and scale snap ready for the piano roll.", "Piano / Bass / Strings / Lead (MIDI, 4-bar clips), scale snap"),
                ] {
                    items.push(BrowserItem::new("template", n, &format!("{d}  -  {c}"), n));
                }
            }
            9 => {
                items.push(BrowserItem::new("header", "Project", "", "header:Project"));
                for (n, d, k) in [
                    ("New project", "Replaces the open project with an empty one", "newproject"),
                    ("Open project...", "Choose a project file", "openproject"),
                    ("Save project", "Writes the open project (asks for a file name the first time)", "saveproject"),
                    ("Save project as...", "Writes the open project to a new file", "saveasproject"),
                ] {
                    items.push(BrowserItem::new("action", n, d, k));
                }
                items.push(BrowserItem::new("header", "Demo", "", "header:Demo"));
                items.push(BrowserItem::new("demo", "Neon Skyline", "Demo project  -  opens as a working copy, the original stays untouched", "demo"));
            }
            10 => hint = "No recordings yet. Takes recorded in a project appear here.".into(),
            _ => {}
        }
        Listing { items, hint }
    }
}

/// The host's source with the built-in lists as the fallback.
pub struct Composite<'a> {
    pub host: Option<&'a dyn BrowserSource>,
    pub fallback: StaticSource,
}

impl Composite<'_> {
    pub fn list(&self, section: usize, folder: Option<&str>) -> Listing {
        if let Some(items) = folder.and_then(|f| self.fallback.group_children(f)) {
            // a virtual group of Instruments / Effects: its rows come from the built-in and plug-in lists, never the host
            return Listing {
                hint: if items.is_empty() {
                    "Nothing in this group.".into()
                } else {
                    String::new()
                },
                items,
            };
        }
        let mut l = self
            .host
            .and_then(|h| h.list(section, folder))
            .unwrap_or_else(|| {
                if folder.is_some() {
                    Listing::default()
                } else {
                    self.fallback.listing(section)
                }
            });
        if section == 0 && folder.is_none() {
            // the Home page lists the Unassigned Content Area below the project: no clip is ever hidden
            l.items.push(BrowserItem::new(
                "header",
                &format!("Unassigned content ({})", self.fallback.unassigned.len()),
                "",
                UNASSIGNED_HEADER,
            ));
            if self.fallback.unassigned.is_empty() {
                l.items.push(BrowserItem::new(
                    "note",
                    "No unassigned clips",
                    "Clips of older projects or kept from a deleted track appear here",
                    "note:unassigned",
                ));
            }
            l.items.extend(self.fallback.unassigned.iter().cloned());
        }
        if section == crate::sidebar::SECTION_PROJECTS && folder.is_none() {
            // the Projects page: the recent projects sit between the buttons and the demo
            let recent = self.host.map(|h| h.recent_projects()).unwrap_or_default();
            if !recent.is_empty() {
                let at = l
                    .items
                    .iter()
                    .position(|i| i.kind == "header" && i.name == "Demo")
                    .unwrap_or(l.items.len());
                let mut add = vec![BrowserItem::new(
                    "header",
                    "Recent projects",
                    "",
                    "header:Recent projects",
                )];
                add.extend(recent);
                l.items.splice(at..at, add);
            }
        }
        l
    }
    pub fn note_recent(&self, path: &str) {
        if let Some(h) = self.host {
            h.note_recent(path);
        }
    }
    pub fn audio_seconds(&self, key: &str) -> Option<f64> {
        self.host.and_then(|h| h.audio_seconds(key))
    }
    pub fn audio_info(&self, key: &str) -> Option<AudioFileInfo> {
        self.host.and_then(|h| h.audio_info(key))
    }
    pub fn prewarm_audio(&self, key: &str) {
        if let Some(h) = self.host {
            h.prewarm_audio(key);
        }
    }
    pub fn audio_pending(&self, key: &str) -> bool {
        self.host.is_some_and(|h| h.audio_pending(key))
    }
    pub fn sample_folders(&self) -> Vec<String> {
        self.host.map(|h| h.sample_folders()).unwrap_or_default()
    }
    pub fn sample_files(&self) -> Vec<BrowserItem> {
        self.host.map(|h| h.sample_files()).unwrap_or_default()
    }
    pub fn all_categories(&self, section: usize) -> Vec<String> {
        if section == 2 || section == 3 {
            return self.fallback.all_categories(section);
        }
        self.host
            .map(|h| h.all_categories(section))
            .unwrap_or_default()
    }
    pub fn roots(&self) -> Vec<String> {
        self.host.map(|h| h.roots()).unwrap_or_default()
    }
    /// The Projects library folder (C-b), if one is set; `None` without a host (this build cannot store it).
    pub fn library_root(&self) -> Option<String> {
        self.host.and_then(|h| h.library_root())
    }
    pub fn set_library_root(&self, path: Option<&str>) {
        if let Some(h) = self.host {
            h.set_library_root(path);
        }
    }
    pub fn places(&self) -> Vec<(String, String)> {
        self.host.map(|h| h.places()).unwrap_or_default()
    }
    pub fn add_folder(&self, path: &str, files: bool) -> Result<String, String> {
        match self.host {
            Some(h) => h.add_folder(path, files),
            None => Err("This build cannot store folders.".into()),
        }
    }
    pub fn remove_folder(&self, path: &str, files: bool) {
        if let Some(h) = self.host {
            h.remove_folder(path, files);
        }
    }
    pub fn rescan(&self) {
        if let Some(h) = self.host {
            h.rescan();
        }
    }
    pub fn read_midi(&self, key: &str) -> Result<Vec<MidiPart>, String> {
        match self.host {
            Some(h) => h.read_midi(key),
            None => Err("MIDI import is not available in this build.".into()),
        }
    }
    pub fn favorites(&self) -> Vec<BrowserItem> {
        self.host.map(|h| h.favorites()).unwrap_or_default()
    }
    pub fn set_favorite(&self, item: &BrowserItem, on: bool) {
        if let Some(h) = self.host {
            h.set_favorite(item, on);
        }
    }
    pub fn forget_recent(&self, path: &str) {
        if let Some(h) = self.host {
            h.forget_recent(path);
        }
    }
    pub fn rename_project(&self, path: &str, new_name: &str) -> Result<String, String> {
        match self.host {
            Some(h) => h.rename_project(path, new_name),
            None => Err("Renaming a project is not available in this build.".into()),
        }
    }
    pub fn duplicate_project(&self, path: &str, new_name: &str) -> Result<String, String> {
        match self.host {
            Some(h) => h.duplicate_project(path, new_name),
            None => Err("Duplicating a project is not available in this build.".into()),
        }
    }
    pub fn duplicate_open_project(
        &self,
        project: &yamaar_model::Project,
        path: &str,
        new_name: &str,
    ) -> Result<String, String> {
        match self.host {
            Some(h) => h.duplicate_open_project(project, path, new_name),
            None => Err("Duplicating a project is not available in this build.".into()),
        }
    }
    pub fn delete_project(&self, path: &str) -> Result<(), String> {
        match self.host {
            Some(h) => h.delete_project(path),
            None => Err("Deleting a project is not available in this build.".into()),
        }
    }
}

/// Everything the painter and the input code need to know about the Browser.
#[derive(Clone, Debug, Default)]
pub struct BrowserState {
    /// The open category (accordion); `None` = all closed.
    pub open: Option<usize>,
    /// Visible rows of the open category (after the search, with folders opened in place).
    pub rows: Vec<BrowserItem>,
    pub hint: String,
    pub selected: Option<usize>,
    pub scroll: f32,
    pub search: String,
    pub search_focus: bool,
    pub open_folders: Vec<String>,
    /// While dragging a row out of the list: its label, pointer position.
    pub drag: Option<(String, f32, f32)>,
    /// Browser Settings: the path being typed, whether the field has focus, the selected folder row (sample folders then roots).
    pub path_text: String,
    pub path_focus: bool,
    pub folder_sel: Option<usize>,
    /// Settings rows: (path, is a Files root) — the sample folders first.
    pub folders: Vec<(String, bool)>,
    pub player: Player,
    /// Instruments / Effects / Samples: the sort order (`SORT_NAMES`) and the category filter (`None` = all).
    pub sort: usize,
    pub category: Option<String>,
    /// The categories found in the open list before the filter (for the category menu).
    pub categories: Vec<String>,
    /// Files: the folder the breadcrumb navigated to (`None` = the roots view with folders opening in place).
    pub files_dir: Option<String>,
    /// Files: the well-known places the breadcrumb names (Home, Desktop, ...), refreshed with the list.
    pub places: Vec<(String, String)>,
    /// The rows a search filters, read once per search session (`None` outside a search).
    pub search_index: Option<SearchIndex>,
}

/// One segment of the Files breadcrumb. `path` is the real directory it leads to; empty = the Files roots view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crumb {
    pub label: String,
    pub path: String,
}

/// The breadcrumb of `path`: "Files", then the longest well-known place that contains it (Desktop beats Home), then one
/// segment per folder below it. Without such a place the segments start at the file-system root. Built from path
/// components, so spaces, non-ASCII names and either kind of separator are handled by the platform's own rules.
pub fn breadcrumb(path: &str, places: &[(String, String)]) -> Vec<Crumb> {
    use std::path::{Component, Path, PathBuf};
    let mut out = vec![Crumb {
        label: "Files".into(),
        path: String::new(),
    }];
    if path.is_empty() {
        return out;
    }
    let p = Path::new(path);
    let best = places
        .iter()
        .filter(|(_, pp)| !pp.is_empty() && p.starts_with(pp))
        .max_by_key(|(_, pp)| Path::new(pp).components().count());
    let (mut acc, rest): (PathBuf, PathBuf) = match best {
        Some((label, pp)) => {
            out.push(Crumb {
                label: label.clone(),
                path: pp.clone(),
            });
            (
                PathBuf::from(pp),
                p.strip_prefix(pp)
                    .map(Path::to_path_buf)
                    .unwrap_or_default(),
            )
        }
        None => (PathBuf::new(), p.to_path_buf()),
    };
    for comp in rest.components() {
        match comp {
            Component::Prefix(pf) => {
                acc.push(pf.as_os_str());
                // "C:" alone means "the current folder of drive C": the segment leads to the drive's root
                out.push(Crumb {
                    label: pf.as_os_str().to_string_lossy().to_string(),
                    path: format!(
                        "{}{}",
                        pf.as_os_str().to_string_lossy(),
                        std::path::MAIN_SEPARATOR
                    ),
                });
            }
            Component::RootDir => {
                acc.push(comp.as_os_str());
                if out.len() == 1 {
                    out.push(Crumb {
                        label: "/".into(),
                        path: acc.to_string_lossy().to_string(),
                    });
                }
            }
            Component::Normal(n) => {
                acc.push(n);
                out.push(Crumb {
                    label: n.to_string_lossy().to_string(),
                    path: acc.to_string_lossy().to_string(),
                });
            }
            Component::CurDir | Component::ParentDir => {}
        }
    }
    out
}

/// Height of the breadcrumb strip above the Files list.
pub const CRUMB_H: f32 = 22.0;

/// A segment as placed in the strip: its box, the text shown (shortened when long) and the folder it leads to.
#[derive(Clone, Debug, PartialEq)]
pub struct CrumbBox {
    pub rect: Rect,
    pub text: String,
    pub path: String,
    pub last: bool,
}

/// Places the segments left to right in `strip`. Width is estimated from the character count (the same function serves
/// drawing and hit-testing, so they always agree). When they do not fit, the leading segments are replaced by one "..."
/// box that leads to the nearest hidden folder; the last segment is always shown.
pub fn crumb_boxes(strip: Rect, crumbs: &[Crumb]) -> Vec<CrumbBox> {
    const SEP: f32 = 12.0;
    let shown = |s: &str| -> String {
        if s.chars().count() > 18 {
            format!("{}...", s.chars().take(15).collect::<String>())
        } else {
            s.to_string()
        }
    };
    let width = |s: &str| s.chars().count() as f32 * 6.6 + 12.0;
    let texts: Vec<String> = crumbs.iter().map(|c| shown(&c.label)).collect();
    let mut first = 0;
    let total = |from: usize| -> f32 {
        let hidden = if from > 0 { width("...") + SEP } else { 0.0 };
        hidden
            + texts[from..].iter().map(|t| width(t)).sum::<f32>()
            + SEP * (texts.len() - from).saturating_sub(1) as f32
    };
    while first + 1 < texts.len() && total(first) > strip.w {
        first += 1;
    }
    let mut out = Vec::new();
    let mut x = strip.x;
    if first > 0 {
        let w = width("...");
        out.push(CrumbBox {
            rect: Rect::new(x, strip.y, w, strip.h),
            text: "...".into(),
            path: crumbs[first - 1].path.clone(),
            last: false,
        });
        x += w + SEP;
    }
    for (i, t) in texts.iter().enumerate().skip(first) {
        let w = width(t).min((strip.right() - x).max(20.0));
        out.push(CrumbBox {
            rect: Rect::new(x, strip.y, w, strip.h),
            text: t.clone(),
            path: crumbs[i].path.clone(),
            last: i + 1 == texts.len(),
        });
        x += w + SEP;
    }
    out
}

impl BrowserState {
    /// The folder the Files breadcrumb shows: the folder it navigated to, else the selected folder, else the folder of the
    /// selected file.
    pub fn files_location(&self) -> Option<String> {
        if self.open != Some(crate::sidebar::SECTION_FILES) {
            return None;
        }
        if let Some(d) = &self.files_dir {
            return Some(d.clone());
        }
        let it = self.selected.and_then(|s| self.rows.get(s))?;
        if it.is_folder() {
            Some(it.key.clone())
        } else {
            std::path::Path::new(&it.key)
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .filter(|p| !p.is_empty())
        }
    }

    pub fn crumbs(&self) -> Vec<Crumb> {
        breadcrumb(&self.files_location().unwrap_or_default(), &self.places)
    }
}

pub const SORT_NAMES: [&str; 4] = ["Default", "Name A-Z", "Name Z-A", "Category"];

/// The sections that carry the sort and category controls.
pub fn has_filters(section: Option<usize>) -> bool {
    matches!(section, Some(2) | Some(3) | Some(4))
}

/// `category` of a row: built-ins carry it after "built-in  -  ", installed plug-ins as the middle part of their detail,
/// samples are grouped by the name of the folder they sit in (Drums, Bass, ...).
pub fn category_of(it: &BrowserItem) -> String {
    match it.kind.as_str() {
        "builtin" if it.key == "builtin:synth" => "Instrument".to_string(),
        "builtin" => it.detail.rsplit("  -  ").next().unwrap_or("").to_string(),
        "plugin" => {
            let parts: Vec<&str> = it.detail.split("  -  ").collect();
            if parts.len() >= 3 {
                parts[1].to_string()
            } else {
                String::new()
            }
        }
        "sample" | "recording" => std::path::Path::new(&it.key)
            .parent()
            .and_then(|d| d.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
        _ => String::new(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PlayerState {
    #[default]
    Idle,
    Playing,
    Paused,
}

/// The Preview Player (`BrowserPanel::PlayerState`): what the card shows.
#[derive(Clone, Debug, Default)]
pub struct Player {
    pub state: PlayerState,
    pub file: String,
    pub seconds: f64,
    pub progress: f32,
    pub volume: f32,
    pub message: String,
    /// The Loop toggle: the preview starts again when it reaches its end.
    pub looping: bool,
    /// Expanded shows the waveform; compact (the default) shows the header and controls only.
    pub expanded: bool,
    /// Real waveform of `peaks_file` as (min, max) slices; empty while decoding or when the file cannot be decoded.
    pub peaks: Vec<(f32, f32)>,
    pub peaks_file: String,
    /// Why there is no waveform (decode error), shown in place of it.
    pub peaks_note: String,
}

/// `m:ss` for a position; `--:--` for a length that is not known.
pub fn format_time(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "--:--".into();
    }
    format!("{}:{:02}", seconds as i64 / 60, seconds as i64 % 60)
}

impl Player {
    /// The name the compact header shows: the message when there is one (a missing or unsupported file), else the file's name.
    pub fn title(&self) -> String {
        if !self.message.is_empty() {
            return self.message.clone();
        }
        if self.file.is_empty() {
            return "Select a sample to preview it".into();
        }
        std::path::Path::new(&self.file)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&self.file)
            .to_string()
    }

    /// The state word and the time for the compact header: `Playing 0:03 / 0:05`, `Paused …`, `Stopped 0:05`.
    /// Empty when there is nothing to play or a message is shown instead.
    pub fn status(&self) -> String {
        if !self.message.is_empty() || self.file.is_empty() {
            return String::new();
        }
        let at = |s: f64| {
            let s = s.max(0.0);
            format!("{}:{:02}", s as i64 / 60, s as i64 % 60)
        };
        let total = format_time(self.seconds);
        match self.state {
            PlayerState::Playing => format!(
                "Playing {} / {}",
                at(self.seconds * self.progress as f64),
                total
            ),
            PlayerState::Paused => format!(
                "Paused {} / {}",
                at(self.seconds * self.progress as f64),
                total
            ),
            PlayerState::Idle => format!("Stopped {total}"),
        }
    }

    /// `playerInfo`: the caption on the right of the card.
    pub fn info(&self) -> String {
        if !self.message.is_empty() {
            return self.message.clone();
        }
        if self.file.is_empty() {
            return "Select a sample to preview it".into();
        }
        let name = std::path::Path::new(&self.file)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&self.file);
        let t = |s: f64| format!("{}:{:02}", s as i64 / 60, s as i64 % 60);
        match self.state {
            PlayerState::Playing => format!(
                "{name}  {} / {}",
                t(self.seconds * self.progress as f64),
                t(self.seconds)
            ),
            PlayerState::Paused => format!("{name}  (paused)"),
            PlayerState::Idle => format!("{name}  {}", t(self.seconds)),
        }
    }
}

/// Play / Stop buttons and the volume slider of the player card.
pub fn player_buttons(card: Rect) -> (Rect, Rect, Rect) {
    let pb = Rect::new(card.x + 8.0, card.y + 4.0, card.w - 16.0, card.h - 8.0);
    let by = pb.y + 18.0 + 6.0 + 5.0;
    let bh = pb.y + pb.h - by;
    let sx = pb.x + 70.0 + 54.0 + 8.0;
    (
        Rect::new(pb.x, by, 64.0, bh),
        Rect::new(pb.x + 70.0, by, 54.0, bh),
        Rect::new(sx + 8.0, by, 106.0, bh),
    )
}

/// The compact card's controls: Play, Stop, Loop and the volume slider on one row under the header.
pub struct CompactPlayer {
    pub header: Rect,
    pub play: Rect,
    pub stop: Rect,
    pub looping: Rect,
    pub volume: Rect,
}

/// The compact card's rectangles, from the card's own bounds.
pub fn player_compact(card: Rect) -> CompactPlayer {
    let pb = Rect::new(card.x + 8.0, card.y + 4.0, card.w - 16.0, card.h - 8.0);
    let row_y = pb.y + 20.0;
    let row_h = (pb.y + pb.h - row_y).max(10.0);
    CompactPlayer {
        header: Rect::new(pb.x, pb.y, pb.w, 16.0),
        play: Rect::new(pb.x, row_y, 46.0, row_h),
        stop: Rect::new(pb.x + 50.0, row_y, 42.0, row_h),
        looping: Rect::new(pb.x + 96.0, row_y, 40.0, row_h),
        volume: Rect::new(pb.x + 140.0, row_y, crate::sidebar::LOOP_SPAN + 4.0, row_h),
    }
}

/// The expand / collapse toggle: at the header's right end, in both states.
pub fn player_toggle(card: Rect) -> Rect {
    let pb = Rect::new(card.x + 8.0, card.y + 4.0, card.w - 16.0, card.h - 8.0);
    Rect::new(
        pb.right() - PLAYER_TOGGLE,
        pb.y,
        PLAYER_TOGGLE,
        PLAYER_TOGGLE,
    )
}

/// Offset (below the card's inner top) and height of the waveform strip on the card with the Loop toggle.
pub const WAVE_TOP: f32 = 18.0;
pub const WAVE_H: f32 = 22.0;
/// The Preview Player's height when compact (header row, control row) and when expanded (with the waveform).
pub const PLAYER_COMPACT_H: f32 = 48.0;
pub const PLAYER_EXPANDED_H: f32 = 74.0;
/// Width kept for the compact header's state and time text.
pub const PLAYER_STATUS_W: f32 = 118.0;
/// Side of the expand / collapse toggle at the header's right end.
pub const PLAYER_TOGGLE: f32 = 16.0;

/// The card's buttons when it carries the Loop toggle: Play, Stop, Loop and the volume slider.
pub fn player_buttons_ex(card: Rect) -> (Rect, Rect, Rect, Rect) {
    let pb = Rect::new(card.x + 8.0, card.y + 4.0, card.w - 16.0, card.h - 8.0);
    let sx = pb.x + crate::sidebar::LOOP_SLIDER_X;
    // the waveform strip takes the space above the buttons
    let by = pb.y + WAVE_TOP + WAVE_H + 4.0;
    let bh = pb.y + pb.h - by;
    (
        Rect::new(pb.x, by, 64.0, bh),
        Rect::new(pb.x + 70.0, by, 54.0, bh),
        Rect::new(pb.x + 130.0, by, 44.0, bh),
        Rect::new(sx + 8.0, by, crate::sidebar::LOOP_SPAN + 4.0, bh),
    )
}

/// Sorts the sibling rows at every depth of a flattened tree, keeping each row's own children directly under it. The
/// sort is stable, so rows that compare equal keep the order the source gave them.
pub fn sort_siblings(
    rows: Vec<BrowserItem>,
    cmp: &dyn Fn(&BrowserItem, &BrowserItem) -> std::cmp::Ordering,
) -> Vec<BrowserItem> {
    fn at(
        rows: &[BrowserItem],
        depth: u8,
        cmp: &dyn Fn(&BrowserItem, &BrowserItem) -> std::cmp::Ordering,
    ) -> Vec<BrowserItem> {
        let mut blocks: Vec<Vec<BrowserItem>> = Vec::new();
        let mut i = 0;
        while i < rows.len() {
            // a sibling is the row at this depth and every deeper row after it, up to the next sibling
            let mut j = i + 1;
            while j < rows.len() && rows[j].depth > depth {
                j += 1;
            }
            let mut block = vec![rows[i].clone()];
            block.extend(at(&rows[i + 1..j], depth + 1, cmp));
            blocks.push(block);
            i = j;
        }
        blocks.sort_by(|a, b| cmp(&a[0], &b[0]));
        blocks.into_iter().flatten().collect()
    }
    at(&rows, 0, cmp)
}

/// Search (`matchesQuery`): every word must occur in the name, the detail or the path, case-insensitive.
pub fn matches_query(it: &BrowserItem, q: &str) -> bool {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let hay = format!("{} {} {}", it.name, it.detail, it.key).to_lowercase();
    q.split_whitespace().all(|w| hay.contains(w))
}

/// The most rows one search session reads from the open section (every folder below it, flattened). Past this the
/// search says so in the list rather than silently hiding matches. It matches the sample scan's own cap.
pub const SEARCH_ROW_BUDGET: usize = 20000;

/// The rows a search filters, read once per search session: every row below the section's top level, flattened, each
/// with the folders that hold it (`context`). Keystrokes filter this in memory, so typing does not read the disk again.
/// It is dropped when the search is emptied, and rebuilt when the section or the Files folder changes.
#[derive(Clone, Debug, Default)]
pub struct SearchIndex {
    pub section: usize,
    pub root: String,
    pub items: Vec<BrowserItem>,
    /// The index reached `SEARCH_ROW_BUDGET` before the end of the section.
    pub truncated: bool,
}

/// Reads `items` and everything below them into `out` for a search, stopping at the budget (returns `true` then).
/// Each row keeps the folders above it in `context`; headers are not searchable.
fn collect_index(
    src: &Composite,
    sec: usize,
    items: Vec<BrowserItem>,
    depth: u8,
    trail: &str,
    favs: &[BrowserItem],
    out: &mut Vec<BrowserItem>,
) -> bool {
    for mut it in items {
        if it.kind == "header" {
            continue;
        }
        if out.len() >= SEARCH_ROW_BUDGET {
            return true;
        }
        it.depth = 0;
        it.favorite = favs.iter().any(|f| f.kind == it.kind && f.key == it.key);
        it.context = trail.to_string();
        let descend = it.is_folder() && depth < 8;
        let key = it.key.clone();
        let child_trail = if trail.is_empty() {
            it.name.clone()
        } else {
            format!("{trail} / {}", it.name)
        };
        out.push(it);
        if descend {
            let kids = src.list(sec, Some(&key)).items;
            if collect_index(src, sec, kids, depth + 1, &child_trail, favs, out) {
                return true;
            }
        }
    }
    false
}

/// The rows of the open list without a search: folders open in place, nothing else is read.
fn push_tree(
    out: &mut Vec<BrowserItem>,
    items: Vec<BrowserItem>,
    depth: u8,
    st: &BrowserState,
    src: &Composite,
    sec: usize,
    st_favs: &[BrowserItem],
) {
    for mut it in items {
        it.depth = depth;
        it.favorite = st_favs.iter().any(|f| f.kind == it.kind && f.key == it.key);
        let open = it.is_folder() && st.open_folders.contains(&it.key) && depth < 8;
        let key = it.key.clone();
        out.push(it);
        if open {
            let kids = src.list(sec, Some(&key)).items;
            push_tree(out, kids, depth + 1, st, src, sec, st_favs);
        }
    }
}

impl BrowserState {
    /// Re-reads the open category from `src` (folders opened in place are expanded recursively; headers vanish while searching).
    pub fn rebuild(&mut self, src: &Composite) {
        let Some(sec) = self.open else {
            self.rows.clear();
            self.hint.clear();
            return;
        };
        if sec == SETTINGS {
            self.rows.clear();
            self.hint.clear();
            self.folders = src
                .sample_folders()
                .into_iter()
                .map(|p| (p, false))
                .chain(src.roots().into_iter().map(|p| (p, true)))
                .collect();
            if self.folder_sel.is_some_and(|s| s >= self.folders.len()) {
                self.folder_sel = None;
            }
            return;
        }
        let favs = src.favorites();
        let files = sec == crate::sidebar::SECTION_FILES;
        if files {
            self.places = src.places();
        } else {
            self.files_dir = None;
        }
        let root = self.files_dir.clone().unwrap_or_default();
        let searching = !self.search.trim().is_empty();
        // a search session reads the section once (its `SearchIndex`); each further keystroke filters that index
        let indexed = searching
            && self
                .search_index
                .as_ref()
                .is_some_and(|i| i.section == sec && i.root == root);
        let mut top = if indexed {
            Listing {
                items: Vec::new(),
                hint: String::new(),
            }
        } else {
            match (&self.files_dir, files) {
                (Some(d), true) => src.list(sec, Some(d)),
                _ => src.list(sec, None),
            }
        };
        if sec == 1 && !indexed {
            top.items = favs
                .iter()
                .cloned()
                .map(|mut f| {
                    f.favorite = true;
                    f
                })
                .collect();
        }
        for it in &mut top.items {
            it.favorite = favs.iter().any(|f| f.kind == it.kind && f.key == it.key);
        }
        let mut rows: Vec<BrowserItem> = Vec::new();
        let mut truncated = false;
        if searching {
            if !indexed {
                let mut items = Vec::new();
                let cut = collect_index(
                    src,
                    sec,
                    std::mem::take(&mut top.items),
                    0,
                    "",
                    &favs,
                    &mut items,
                );
                self.search_index = Some(SearchIndex {
                    section: sec,
                    root,
                    items,
                    truncated: cut,
                });
            }
            if let Some(idx) = &self.search_index {
                truncated = idx.truncated;
                rows = idx
                    .items
                    .iter()
                    .filter(|r| r.kind != "header" && matches_query(r, &self.search))
                    .cloned()
                    .collect();
            }
        } else {
            self.search_index = None;
            push_tree(&mut rows, top.items, 0, self, src, sec, &favs);
        }
        if has_filters(self.open) {
            // the categories of the whole section, not of the rows expanded now: collapsing a folder never drops one
            let mut cats = src.all_categories(sec);
            cats.sort_by_key(|c| c.to_lowercase());
            cats.dedup();
            if self.category.as_ref().is_some_and(|c| !cats.contains(c)) {
                self.category = None;
            }
            self.categories = cats;
            if let Some(cat) = &self.category {
                // folders stay, so the tree can still be opened while a category is chosen
                rows.retain(|r| r.is_folder() || category_of(r) == *cat);
            }
            // the sort applies to the siblings at every level: a folder or group keeps its children under it
            rows = match self.sort {
                1 => sort_siblings(rows, &|a, b| {
                    a.name.to_lowercase().cmp(&b.name.to_lowercase())
                }),
                2 => sort_siblings(rows, &|a, b| {
                    b.name.to_lowercase().cmp(&a.name.to_lowercase())
                }),
                3 => sort_siblings(rows, &|a, b| {
                    (category_of(a).to_lowercase(), a.name.to_lowercase())
                        .cmp(&(category_of(b).to_lowercase(), b.name.to_lowercase()))
                }),
                _ => rows, // Default: the list as the source gives it
            };
        } else {
            self.categories.clear();
        }
        if sec == 1 && top.hint.is_empty() && rows.is_empty() {
            top.hint = "No favorites yet. Click the star next to a sample, plugin, pack, template or project.".into();
        }
        self.hint = if searching && truncated {
            format!("Only the first {SEARCH_ROW_BUDGET} items are searched: narrow the search.")
        } else if searching && rows.is_empty() {
            format!(
                "Nothing matches \"{}\" in {}.",
                self.search,
                crate::sidebar::BROWSER_SECTIONS[sec]
            )
        } else if rows.is_empty() {
            top.hint
        } else {
            String::new()
        };
        // the selection follows its row, not its number: the same row stays selected when rows above it open, close or drop out
        let prev = self
            .selected
            .and_then(|i| self.rows.get(i))
            .map(|r| (r.kind.clone(), r.key.clone()));
        self.selected =
            prev.and_then(|(kind, key)| rows.iter().position(|r| r.kind == kind && r.key == key));
        self.rows = rows;
        self.scroll = self.scroll.clamp(0.0, self.max_scroll(0.0));
    }

    /// Drops the search's index so the next keystroke re-reads the section (call after folders are added, removed or rescanned).
    pub fn forget_search_index(&mut self) {
        self.search_index = None;
    }

    /// Content height of the list minus the viewport height.
    pub fn max_scroll(&self, view_h: f32) -> f32 {
        (self.rows.len() as f32 * ROW_H - view_h).max(0.0)
    }
}

/// Geometry of the side panel (`BrowserPanel::resized`, accordion mode).
pub struct BrowserLayout {
    pub search: Rect,
    pub clear: Rect,
    pub chips: [Rect; SECTIONS],
    /// The open category's framed panel and its list area.
    pub content: Option<Rect>,
    pub list: Option<Rect>,
    /// Files: the breadcrumb strip (the list starts below it).
    pub crumbs: Option<Rect>,
    pub hint: Rect,
    pub player: Rect,
}

impl BrowserLayout {
    /// `area`: the whole side area (rail + panel).
    /// The layout with the Preview Player expanded (the geometry the Browser has always had).
    pub fn new(area: Rect, open: Option<usize>) -> BrowserLayout {
        BrowserLayout::with_player_h(area, open, PLAYER_EXPANDED_H)
    }

    /// The layout of the Browser as it is now: the Preview Player is compact or expanded as the state says.
    pub fn for_state(area: Rect, st: &BrowserState) -> BrowserLayout {
        let h = if st.player.expanded {
            PLAYER_EXPANDED_H
        } else {
            PLAYER_COMPACT_H
        };
        BrowserLayout::with_player_h(area, st.open, h)
    }

    /// The layout for a Preview Player `player_h` tall. The player stays anchored to the panel's bottom edge and the
    /// tree takes whatever is left between the category list and the player.
    pub fn with_player_h(area: Rect, open: Option<usize>, player_h: f32) -> BrowserLayout {
        let panel_x = area.x + 44.0;
        let cx = panel_x + 8.0;
        let cw = area.w - 44.0 - 16.0;
        let top = area.y + 31.0 + 6.0;
        let ch = area.h - 31.0 - 12.0;
        let search = Rect::new(cx, top, cw, 34.0);
        let clear = Rect::new(search.right() - 29.0, search.y + 5.0, 24.0, 24.0);
        let player = Rect::new(cx, top + ch - player_h, cw, player_h);
        let region_h = ch - 34.0 - 8.0 - player_h - 6.0;
        let rows_h = SECTIONS as f32 * (CHIP_H + CHIP_GAP);
        let content_h = if open.is_some() {
            (region_h - rows_h).max(60.0)
        } else {
            0.0
        };
        let mut y = top + 34.0 + 8.0;
        let mut chips = [Rect::new(0.0, 0.0, 0.0, 0.0); SECTIONS];
        let mut content = None;
        for (i, chip) in chips.iter_mut().enumerate() {
            *chip = Rect::new(cx, y, cw, CHIP_H);
            y += CHIP_H + CHIP_GAP;
            if open == Some(i) {
                content = Some(Rect::new(cx, y, cw, content_h));
                y += content_h + CHIP_GAP;
            }
        }
        let mut list = content.map(|c| Rect::new(c.x + 5.0, c.y + 5.0, c.w - 10.0, c.h - 10.0));
        let mut crumbs = None;
        if open == Some(crate::sidebar::SECTION_FILES) {
            if let Some(l) = list {
                crumbs = Some(Rect::new(l.x, l.y, l.w, CRUMB_H));
                list = Some(Rect::new(
                    l.x,
                    l.y + CRUMB_H + 2.0,
                    l.w,
                    (l.h - CRUMB_H - 2.0).max(0.0),
                ));
            }
        }
        BrowserLayout {
            crumbs,
            search,
            clear,
            chips,
            content,
            list,
            hint: Rect::new(cx, y + 8.0, cw, 34.0),
            player,
        }
    }

    pub fn row_at(&self, st: &BrowserState, x: f32, y: f32) -> Option<usize> {
        let l = self.list?;
        if x < l.x || x >= l.right() || y < l.y || y >= l.bottom() {
            return None;
        }
        let i = ((y - l.y + st.scroll) / ROW_H).floor();
        (i >= 0.0 && (i as usize) < st.rows.len()).then_some(i as usize)
    }
}

/// Browser Settings page inside the list area: path field, two Add buttons, the folder rows, Remove.
pub struct SettingsLayout {
    pub field: Rect,
    pub add_samples: Rect,
    pub add_files: Rect,
    pub rows_y: f32,
    pub remove: Rect,
    pub list: Rect,
}

pub const SETTINGS_ROW_H: f32 = 26.0;

impl SettingsLayout {
    pub fn new(l: Rect) -> SettingsLayout {
        let field = Rect::new(l.x, l.y, l.w, 28.0);
        let by = l.y + 34.0;
        let rows_y = l.y + 84.0;
        SettingsLayout {
            field,
            add_samples: Rect::new(l.x, by, 128.0, 24.0),
            add_files: Rect::new(l.x + 134.0, by, 90.0, 24.0),
            rows_y,
            remove: Rect::new(l.right() - 72.0, l.bottom() - 26.0, 72.0, 24.0),
            list: Rect::new(l.x, rows_y, l.w, (l.bottom() - 30.0 - rows_y).max(0.0)),
        }
    }
    pub fn row_at(&self, n: usize, x: f32, y: f32) -> Option<usize> {
        if x < self.list.x || x >= self.list.right() || y < self.list.y || y >= self.list.bottom() {
            return None;
        }
        let i = ((y - self.list.y) / SETTINGS_ROW_H) as usize;
        (i < n).then_some(i)
    }
}

/// What the Preview Player asks the host's audio to do.
#[derive(Clone, Debug, PartialEq)]
pub enum PreviewRequest {
    Play(String),
    Pause,
    Resume,
    Stop,
    Volume(f32),
    Loop(bool),
}

/// What a new project from a template is built from: a built-in template by name, or a custom template file.
#[derive(Clone, Debug, PartialEq)]
pub enum TemplateSource {
    Builtin(String),
    File(String),
}

/// The settings of a new project from a template (the original's template page: name, tempo, time signature, metronome).
#[derive(Clone, Debug, PartialEq)]
pub struct TemplateSettings {
    pub source: TemplateSource,
    /// The new project's name; an empty name means the host's default.
    pub name: String,
    pub bpm: f64,
    pub sig_num: i64,
    pub sig_den: i64,
    pub metronome: bool,
    /// Root (0 = C .. 11 = B) and scale (index into `yamaar_midi::scales::ALL_SCALES`); `None` = no key.
    pub key: Option<(i64, i64)>,
}

/// What the Browser asks the host to do with the whole project.
#[derive(Clone, Debug, PartialEq)]
pub enum ProjectRequest {
    /// Replace the project with a new one built from the named template ("Beat Making", ...).
    NewFromTemplate(String),
    /// Replace the project with a new one from a template with the settings the Dashboard's template page holds.
    NewFromTemplateWith(TemplateSettings),
    /// Save the open project as a custom template with this name (the host writes the file).
    SaveTemplate(String),
    /// Delete the custom template file at this path (the projects made from it stay).
    DeleteTemplate(String),
    /// Show the built-in demo project ("Neon Skyline") as a working copy.
    OpenDemo,
    /// Open the project file at this path.
    OpenFile(String),
    /// Ask for a project file with the system's file dialog, then open it.
    BrowseOpen,
    /// Ask for a file name with the system's file dialog, then save the open project there.
    SaveAs,
    /// The open project's saved file was renamed (Projects page "Rename Project..."): the host's own notion of where
    /// the open project lives moves to this path too. No file is touched here - the rename already happened.
    ProjectFileRenamed(String),
}
