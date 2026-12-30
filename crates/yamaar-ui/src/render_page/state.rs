//! Form state and the checks of `RenderPanel::buildRequest` (see `RenderDialog.cpp`).

use super::textfield::TextField;
use crate::studio::parse_time;

/// File formats the page offers: name, file extension, bit depths. Same order as `yamaar_engine::export::FileFormat::ALL`
/// and its `sample_formats()` (a test in `yamaar-app` keeps the two in step).
pub const FORMATS: [(&str, &str, &[&str]); 7] = [
    (
        "WAV",
        "wav",
        &["16-bit", "24-bit", "32-bit", "32-bit float"],
    ),
    (
        "AIFF",
        "aiff",
        &["16-bit", "24-bit", "32-bit", "32-bit float"],
    ),
    ("FLAC", "flac", &["16-bit", "24-bit"]),
    // the depth list of the lossy formats is their bit rate
    (
        "MP3",
        "mp3",
        &["128 kbps", "192 kbps", "256 kbps", "320 kbps"],
    ),
    (
        "OGG",
        "ogg",
        &["128 kbps", "192 kbps", "256 kbps", "320 kbps"],
    ),
    (
        "CAF",
        "caf",
        &["16-bit", "24-bit", "32-bit", "32-bit float"],
    ),
    ("AU", "au", &["16-bit", "24-bit", "32-bit", "32-bit float"]),
];
pub const RATES: [u32; 4] = [44100, 48000, 88200, 96000];
/// Choices of "Max tail", in seconds.
pub const MAX_TAILS: [u32; 5] = [2, 5, 10, 20, 30];
pub const RANGE_NAMES: [&str; 4] = [
    "Entire project",
    "Loop range",
    "Selected clips",
    "Custom range",
];

const DEFAULT_DESTINATION: &str = "~/Music/YamAarStudio/Renders";
const MAX_NAME_CHARS: usize = 150;
const FORBIDDEN: &str = "\\/:*?\"<>|";
const KNOWN_EXTENSIONS: [&str; 8] = ["wav", "aiff", "aif", "flac", "mp3", "ogg", "m4a", "caf"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeKind {
    Entire,
    Loop,
    Selected,
    Custom,
}

impl RangeKind {
    pub const ALL: [RangeKind; 4] = [
        RangeKind::Entire,
        RangeKind::Loop,
        RangeKind::Selected,
        RangeKind::Custom,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Filename,
    Destination,
    Start,
    End,
}

/// What the check needs to know about the open project.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderContext {
    /// Beats per bar.
    pub sig_num: i32,
    pub loop_start: f64,
    pub loop_end: f64,
    /// Start of the first and end of the last selected clip, in beats.
    pub selected: Option<(f64, f64)>,
}

/// A checked form: everything the host needs to run the export.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderForm {
    /// File name with the extension of the chosen format.
    pub file_name: String,
    /// The folder as typed ("~" not yet expanded).
    pub destination: String,
    pub format: usize,
    pub depth: usize,
    pub rate: u32,
    pub mono: bool,
    pub start_beat: f64,
    /// `None` = end of the last clip.
    pub end_beat: Option<f64>,
    pub normalise: bool,
    pub dither: bool,
    pub tail: bool,
    pub max_tail_seconds: u32,
    /// One file per track instead of one mix: the file name becomes the prefix of every stem file.
    pub stems: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RenderRequest {
    /// Run the export. `overwrite` is true once the user agreed to replace an existing file.
    Start {
        form: RenderForm,
        overwrite: bool,
    },
    Cancel,
    /// Ask the system's folder dialog for the destination folder (the host answers with `set_destination`).
    BrowseDestination,
}

pub struct RenderState {
    pub filename: TextField,
    pub destination: TextField,
    pub start: TextField,
    pub end: TextField,
    /// The name offered by default, so the field can follow the project name until the user edits it.
    auto_name: String,
    pub focus: Option<Field>,
    /// Whether the Render window is on screen (presentation only; the export does not depend on it).
    pub window_open: bool,
    pub format: usize,
    pub rate: usize,
    pub depth: usize,
    pub mono: bool,
    pub range: RangeKind,
    pub normalise: bool,
    pub dither: bool,
    pub tail: bool,
    pub max_tail: usize,
    /// "One file per track (stems)".
    pub stems: bool,
    pub running: bool,
    pub progress: f32,
    pub state_text: String,
    /// The state line is an error (drawn in the danger colour).
    pub state_error: bool,
    pub summary: String,
    /// A form waiting for the answer to "Replace existing file?".
    pub confirm: Option<(RenderForm, String)>,
    pub scroll: f32,
    pub requests: Vec<RenderRequest>,
}

fn default_name(project_name: &str) -> String {
    let n = project_name.trim();
    if n.is_empty() {
        "mix".into()
    } else {
        format!("{n} - mix")
    }
}

impl RenderState {
    pub fn new(project_name: &str) -> RenderState {
        let auto = default_name(project_name);
        RenderState {
            filename: TextField::new(&auto),
            destination: TextField::new(DEFAULT_DESTINATION),
            start: TextField::new("1.1.000"),
            end: TextField::new("5.1.000"),
            auto_name: auto,
            focus: None,
            window_open: false,
            format: 0,
            rate: 1,
            depth: 1,
            mono: false,
            range: RangeKind::Entire,
            normalise: true,
            dither: false,
            tail: true,
            max_tail: 2,
            stems: false,
            running: false,
            progress: 0.0,
            state_text: String::new(),
            state_error: false,
            summary: String::new(),
            confirm: None,
            scroll: 0.0,
            requests: Vec::new(),
        }
    }

    /// The file name follows the project name until the user has edited it.
    pub fn follow_project_name(&mut self, project_name: &str) {
        let auto = default_name(project_name);
        if auto != self.auto_name {
            if self.filename.text() == self.auto_name {
                self.filename.set(&auto);
            }
            self.auto_name = auto;
        }
    }

    pub fn field_mut(&mut self, f: Field) -> &mut TextField {
        match f {
            Field::Filename => &mut self.filename,
            Field::Destination => &mut self.destination,
            Field::Start => &mut self.start,
            Field::End => &mut self.end,
        }
    }

    pub fn focused_field(&mut self) -> Option<&mut TextField> {
        self.focus.map(|f| self.field_mut(f))
    }

    pub fn depth_names(&self) -> &'static [&'static str] {
        FORMATS[self.format.min(FORMATS.len() - 1)].2
    }

    /// True for the lossy formats (MP3, OGG): their "depth" is a bit rate.
    pub fn is_lossy(&self) -> bool {
        matches!(FORMATS[self.format.min(FORMATS.len() - 1)].1, "mp3" | "ogg")
    }

    pub fn depth_is_16(&self) -> bool {
        self.depth == 0 && !self.is_lossy()
    }

    pub fn set_format(&mut self, i: usize) {
        if i < FORMATS.len() {
            self.format = i;
            // keep the depth when the new format has it, otherwise the nearest one
            self.depth = self.depth.min(self.depth_names().len() - 1);
            self.fix_dither();
        }
    }

    pub fn set_depth(&mut self, i: usize) {
        if i < self.depth_names().len() {
            self.depth = i;
            self.fix_dither();
        }
    }

    /// Dither is only for 16-bit files: it is cleared when another depth is chosen.
    fn fix_dither(&mut self) {
        if !self.depth_is_16() {
            self.dither = false;
        }
    }

    pub fn toggle_dither(&mut self) {
        if self.depth_is_16() {
            self.dither = !self.dither;
        }
    }

    pub fn custom_range(&self) -> bool {
        self.range == RangeKind::Custom
    }

    // ---- running state, driven by the host ----

    pub fn begin(&mut self) {
        self.running = true;
        self.progress = 0.0;
        self.state_text = "Starting...".into();
        self.state_error = false;
        self.summary.clear();
        self.confirm = None;
        self.focus = None;
    }

    pub fn set_progress(&mut self, fraction: f32, stage: &str) {
        self.progress = fraction.clamp(0.0, 1.0);
        self.state_text = format!("{stage} {}%", (self.progress * 100.0).round() as i32);
    }

    pub fn finish(&mut self, state: &str, summary: &str) {
        self.running = false;
        self.state_error = false;
        self.state_text = state.into();
        self.summary = summary.into();
    }

    /// Like `finish`, for a state line that reports an error.
    pub fn finish_error(&mut self, state: &str, summary: &str) {
        self.finish(state, summary);
        self.state_error = true;
    }

    /// The target file exists: ask before replacing it.
    pub fn ask_replace(&mut self, form: RenderForm, file: &str) {
        self.confirm = Some((form, file.to_string()));
        self.state_error = false;
        self.state_text = "Replace existing file?".into();
        self.summary = file.to_string();
    }

    pub fn answer_replace(&mut self, replace: bool) {
        if let Some((form, _)) = self.confirm.take() {
            if replace {
                self.requests.push(RenderRequest::Start {
                    form,
                    overwrite: true,
                });
            } else {
                self.finish("Cancelled. The existing file was kept.", "");
            }
        }
    }

    /// The Render button: checks the form and queues the export, or shows what is wrong.
    pub fn press_render(&mut self, ctx: &RenderContext) {
        match self.build(ctx) {
            Ok(form) => self.requests.push(RenderRequest::Start {
                form,
                overwrite: false,
            }),
            Err(e) => self.finish_error(&e, ""),
        }
    }

    /// The folder the dialog returned.
    pub fn set_destination(&mut self, folder: &str) {
        self.destination.set(folder);
    }

    pub fn press_cancel(&mut self) {
        if self.running {
            self.requests.push(RenderRequest::Cancel);
            self.state_text = "Cancelling...".into();
            self.state_error = false;
        }
    }

    /// `RenderPanel::buildRequest`: the messages are the original's.
    pub fn build(&self, ctx: &RenderContext) -> Result<RenderForm, String> {
        let (_, ext, _) = FORMATS[self.format];
        let name = file_stem(self.filename.text())?;
        let destination = self.destination.text().trim().to_string();
        if destination.is_empty() {
            return Err("Choose a destination folder.".into());
        }
        if !is_full_path(&destination) {
            return Err("Enter the full path of the destination folder (or use Browse...).".into());
        }
        let (start_beat, end_beat) = match self.range {
            RangeKind::Entire => (0.0, None),
            RangeKind::Loop => {
                if ctx.loop_end <= ctx.loop_start {
                    return Err("The loop range is empty. Set a loop range first.".into());
                }
                (ctx.loop_start, Some(ctx.loop_end))
            }
            RangeKind::Selected => match ctx.selected {
                Some((a, b)) if b > a => (a, Some(b)),
                _ => {
                    return Err("No clips are selected. Select clips in the arrangement first, or choose another range.".into())
                }
            },
            RangeKind::Custom => {
                let a = parse_position(self.start.text(), ctx.sig_num).ok_or(
                    "Start is not a valid position. Use bar.beat.tick, for example 5.1.000.",
                )?;
                let b = parse_position(self.end.text(), ctx.sig_num).ok_or(
                    "End is not a valid position. Use bar.beat.tick, for example 5.1.000.",
                )?;
                if b <= a {
                    return Err("The end must be after the start.".into());
                }
                (a, Some(b))
            }
        };
        Ok(RenderForm {
            file_name: format!("{name}.{ext}"),
            destination,
            format: self.format,
            depth: self.depth,
            rate: RATES[self.rate.min(RATES.len() - 1)],
            mono: self.mono,
            start_beat,
            end_beat,
            normalise: self.normalise,
            dither: self.dither && self.depth_is_16(),
            tail: self.tail,
            max_tail_seconds: MAX_TAILS[self.max_tail.min(MAX_TAILS.len() - 1)],
            stems: self.stems,
        })
    }
}

/// The typed name without a known audio extension, checked for length and forbidden characters.
fn file_stem(typed: &str) -> Result<String, String> {
    let mut name = typed.trim().to_string();
    if name.is_empty() {
        return Err("Enter a file name.".into());
    }
    if let Some((stem, ext)) = name.rsplit_once('.') {
        if KNOWN_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()) && !stem.is_empty() {
            name = stem.trim().to_string();
        }
    }
    if name.is_empty() {
        return Err("Enter a file name.".into());
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err("The file name is too long.".into());
    }
    if name
        .chars()
        .any(|c| FORBIDDEN.contains(c) || c.is_control())
    {
        return Err(
            "The file name contains characters that are not allowed (\\ / : * ? \" < > |).".into(),
        );
    }
    Ok(name)
}

/// "~", "~/..." and absolute paths (Unix "/", Windows "C:\" or "\\") are full paths.
fn is_full_path(p: &str) -> bool {
    let b = p.as_bytes();
    p == "~"
        || p.starts_with("~/")
        || p.starts_with("~\\")
        || p.starts_with('/')
        || p.starts_with("\\\\")
        || (b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b[2] == b'\\' || b[2] == b'/'))
}

/// "bar.beat.tick", "bar.beat" or "bar", all 1-based, strict (`parsePosition`); the result is in beats.
pub fn parse_position(text: &str, beats_per_bar: i32) -> Option<f64> {
    let t = text.trim();
    if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let parts: Vec<&str> = t.split('.').collect();
    if parts.len() > 3 {
        return None;
    }
    let num = |s: &str| s.parse::<i64>().unwrap_or(0);
    let bar = num(parts[0]);
    let beat = parts.get(1).map_or(1, |s| num(s));
    let tick = parts.get(2).map_or(0, |s| num(s));
    if bar < 1 || beat < 1 || beat > beats_per_bar as i64 || !(0..=959).contains(&tick) {
        return None;
    }
    Some(parse_time(t, beats_per_bar, false, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> RenderContext {
        RenderContext {
            sig_num: 4,
            loop_start: 0.0,
            loop_end: 0.0,
            selected: None,
        }
    }

    #[test]
    fn positions_are_strict() {
        assert_eq!(parse_position("1.1.000", 4), Some(0.0));
        assert_eq!(parse_position("2", 4), Some(4.0));
        assert_eq!(parse_position("2.3", 4), Some(6.0));
        assert_eq!(parse_position("1.1.480", 4), Some(0.5));
        for bad in [
            "", "0.1.0", "1.5.0", "1.1.960", "1.1.1.1", "a", "1,1", "-1.1.0", "1..1",
        ] {
            assert_eq!(parse_position(bad, 4), None, "{bad}");
        }
    }

    #[test]
    fn default_name_follows_the_project_until_edited() {
        let mut s = RenderState::new("Neon Skyline");
        assert_eq!(s.filename.text(), "Neon Skyline - mix");
        s.follow_project_name("Other");
        assert_eq!(s.filename.text(), "Other - mix");
        s.filename.set("mine");
        s.follow_project_name("Third");
        assert_eq!(s.filename.text(), "mine");
        assert_eq!(RenderState::new("  ").filename.text(), "mix");
    }

    #[test]
    fn file_name_errors_use_the_originals_texts() {
        let mut s = RenderState::new("p");
        s.filename.set("   ");
        assert_eq!(s.build(&ctx()).unwrap_err(), "Enter a file name.");
        s.press_render(&ctx());
        assert!(s.state_error && s.state_text == "Enter a file name.");
        s.finish("Done. The file was written.", "");
        assert!(!s.state_error);
        s.filename.set(&"a".repeat(151));
        assert_eq!(s.build(&ctx()).unwrap_err(), "The file name is too long.");
        s.filename.set("a/b");
        assert!(s
            .build(&ctx())
            .unwrap_err()
            .starts_with("The file name contains characters"));
        s.filename.set("song.WAV");
        assert_eq!(s.build(&ctx()).unwrap().file_name, "song.wav");
        s.set_format(1);
        s.filename.set("song.wav");
        assert_eq!(s.build(&ctx()).unwrap().file_name, "song.aiff");
        s.filename.set("v1.2 mix");
        assert_eq!(s.build(&ctx()).unwrap().file_name, "v1.2 mix.aiff");
    }

    #[test]
    fn destination_errors() {
        let mut s = RenderState::new("p");
        s.destination.set("  ");
        assert_eq!(s.build(&ctx()).unwrap_err(), "Choose a destination folder.");
        s.destination.set("renders");
        assert_eq!(
            s.build(&ctx()).unwrap_err(),
            "Enter the full path of the destination folder (or use Browse...)."
        );
        for ok in ["~", "~/x", "/tmp", "C:\\x", "\\\\srv\\x"] {
            s.destination.set(ok);
            assert!(s.build(&ctx()).is_ok(), "{ok}");
        }
    }

    #[test]
    fn range_choices() {
        let mut s = RenderState::new("p");
        let f = s.build(&ctx()).unwrap();
        assert_eq!((f.start_beat, f.end_beat), (0.0, None));
        s.range = RangeKind::Loop;
        assert_eq!(
            s.build(&ctx()).unwrap_err(),
            "The loop range is empty. Set a loop range first."
        );
        let c = RenderContext {
            loop_start: 4.0,
            loop_end: 8.0,
            ..ctx()
        };
        let f = s.build(&c).unwrap();
        assert_eq!((f.start_beat, f.end_beat), (4.0, Some(8.0)));
        s.range = RangeKind::Selected;
        assert!(s
            .build(&ctx())
            .unwrap_err()
            .starts_with("No clips are selected."));
        let c = RenderContext {
            selected: Some((2.0, 6.0)),
            ..ctx()
        };
        assert_eq!(s.build(&c).unwrap().end_beat, Some(6.0));
        s.range = RangeKind::Custom;
        s.start.set("2.1.000");
        s.end.set("3.1.000");
        let f = s.build(&ctx()).unwrap();
        assert_eq!((f.start_beat, f.end_beat), (4.0, Some(8.0)));
        s.end.set("2.1.000");
        assert_eq!(
            s.build(&ctx()).unwrap_err(),
            "The end must be after the start."
        );
        s.end.set("x");
        assert!(s
            .build(&ctx())
            .unwrap_err()
            .starts_with("End is not a valid position."));
        s.start.set("0.1.0");
        assert!(s
            .build(&ctx())
            .unwrap_err()
            .starts_with("Start is not a valid position."));
    }

    #[test]
    fn dither_is_only_for_16_bit() {
        let mut s = RenderState::new("p");
        s.toggle_dither();
        assert!(!s.dither, "24-bit is the default depth");
        s.set_depth(0);
        s.toggle_dither();
        assert!(s.dither);
        s.set_depth(1);
        assert!(!s.dither, "the choice is cleared with the depth");
        s.set_depth(0);
        s.dither = true;
        assert!(s.build(&ctx()).unwrap().dither);
    }

    #[test]
    fn format_change_keeps_a_valid_depth() {
        let mut s = RenderState::new("p");
        s.set_depth(3); // 32-bit float
        s.set_format(2); // FLAC has two depths
        assert_eq!(s.depth_names().len(), 2);
        assert!(s.depth < 2);
    }

    #[test]
    fn replace_confirmation_queues_or_cancels() {
        let mut s = RenderState::new("p");
        let form = s.build(&ctx()).unwrap();
        s.ask_replace(form.clone(), "/x/a.wav");
        s.answer_replace(true);
        assert_eq!(
            s.requests,
            vec![RenderRequest::Start {
                form: form.clone(),
                overwrite: true
            }]
        );
        s.requests.clear();
        s.ask_replace(form, "/x/a.wav");
        s.answer_replace(false);
        assert!(s.requests.is_empty());
        assert_eq!(s.state_text, "Cancelled. The existing file was kept.");
    }

    #[test]
    fn running_state_text_and_cancel() {
        let mut s = RenderState::new("p");
        s.press_cancel();
        assert!(s.requests.is_empty(), "nothing to cancel");
        s.begin();
        assert_eq!(s.state_text, "Starting...");
        s.set_progress(0.456, "Rendering");
        assert_eq!(s.state_text, "Rendering 46%");
        s.press_cancel();
        assert_eq!(s.requests, vec![RenderRequest::Cancel]);
        s.finish("Cancelled. No file was written.", "");
        assert!(!s.running);
    }
}
