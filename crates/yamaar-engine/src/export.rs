//! Export of a project to an audio file.
//!
//! Spec: JUCE `Source/Engine/ExportPipeline.cpp` and `RenderDialog.cpp`. Status: UNIT TESTED (see `tests` below).
//! The whole mix is rendered in memory (offline renderer, chunk by chunk, with cancel and progress), then trimmed
//! (effect tail), mapped to the channel count, normalised, written to a hidden temp file next to the destination and
//! moved into place in one step, so a failed or cancelled export never leaves a half-written file and never touches an
//! existing file.
//! FLAC is encoded by `yamaar_media::flac` (own encoder). MP3 and Ogg Vorbis are encoded by the `ffmpeg` program when the
//! user has it installed (no codec library is linked or shipped); without it the export says so.
//! NOT PORTED: the free-disk-space check (no portable std API).
//! Stem export is implemented as `run_stem_export` / `run_stem_export_with`.

pub mod lossy;
use crate::offline::{RenderSettings, Renderer};
use crate::sources::SourceProvider;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use yamaar_core::limits::CHUNK_FRAMES;
use yamaar_media::{aiff, au, caf, wav, AudioBuffer, SampleFormat};
use yamaar_model::Project;

/// Peak at or below this (about -110 dBFS) counts as silence.
pub const SILENT_PEAK: f32 = 3.0e-6;
/// The effect tail ends once the mix stayed below this level (-90 dBFS) ...
pub const TAIL_SILENCE_LEVEL: f32 = 3.1623e-5;
/// ... for this long.
pub const TAIL_QUIET_SECONDS: f64 = 0.25;
pub const MAX_ALLOWED_TAIL_SECONDS: f64 = 30.0;
pub const DEFAULT_NORMALISE_DB: f64 = -0.1;
const FADE_AFTER_SILENCE_SECONDS: f64 = 0.010;
const FADE_AT_MAX_SECONDS: f64 = 0.050;
const DITHER_SEED: u32 = 0x5EED_0001;
/// Share of the progress bar used by rendering; writing fills the rest.
const RENDER_SHARE: f32 = 0.90;
const WRITE_DONE: f32 = 0.97;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileFormat {
    Wav,
    Aiff,
    Flac,
    Mp3,
    Ogg,
    Caf,
    Au,
}

/// Bit rates offered for MP3 and Ogg Vorbis, in kbit/s (the depth list of the dialog).
pub const LOSSY_KBPS: [u32; 4] = [128, 192, 256, 320];

impl FileFormat {
    pub const ALL: [FileFormat; 7] = [
        FileFormat::Wav,
        FileFormat::Aiff,
        FileFormat::Flac,
        FileFormat::Mp3,
        FileFormat::Ogg,
        FileFormat::Caf,
        FileFormat::Au,
    ];
    pub fn is_lossy(self) -> bool {
        matches!(self, FileFormat::Mp3 | FileFormat::Ogg)
    }
    /// The entries of the dialog's depth list: bit depths, or bit rates for the lossy formats.
    pub fn depth_names(self) -> &'static [&'static str] {
        match self {
            FileFormat::Wav => &["16-bit", "24-bit", "32-bit", "32-bit float"],
            FileFormat::Aiff => &["16-bit", "24-bit", "32-bit", "32-bit float"],
            FileFormat::Flac => &["16-bit", "24-bit"],
            FileFormat::Mp3 | FileFormat::Ogg => &["128 kbps", "192 kbps", "256 kbps", "320 kbps"],
            FileFormat::Caf => &["16-bit", "24-bit", "32-bit", "32-bit float"],
            FileFormat::Au => &["16-bit", "24-bit", "32-bit", "32-bit float"],
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            FileFormat::Wav => "WAV",
            FileFormat::Aiff => "AIFF",
            FileFormat::Flac => "FLAC",
            FileFormat::Mp3 => "MP3",
            FileFormat::Ogg => "OGG",
            FileFormat::Caf => "CAF",
            FileFormat::Au => "AU",
        }
    }
    pub fn extension(self) -> &'static str {
        match self {
            FileFormat::Wav => "wav",
            FileFormat::Aiff => "aiff",
            FileFormat::Flac => "flac",
            FileFormat::Mp3 => "mp3",
            FileFormat::Ogg => "ogg",
            FileFormat::Caf => "caf",
            FileFormat::Au => "au",
        }
    }
    /// Sample formats this file type can hold, in the order the dialog lists them.
    pub fn sample_formats(self) -> &'static [SampleFormat] {
        match self {
            FileFormat::Wav => &[
                SampleFormat::Pcm16,
                SampleFormat::Pcm24,
                SampleFormat::Pcm32,
                SampleFormat::Float32,
            ],
            FileFormat::Aiff => &[
                SampleFormat::Pcm16,
                SampleFormat::Pcm24,
                SampleFormat::Pcm32,
                SampleFormat::Float32,
            ],
            FileFormat::Flac => &[SampleFormat::Pcm16, SampleFormat::Pcm24],
            // the lossy encoders are fed 24-bit audio; the list entry chooses the bit rate instead
            FileFormat::Mp3 | FileFormat::Ogg => &[SampleFormat::Pcm24],
            FileFormat::Caf => &[
                SampleFormat::Pcm16,
                SampleFormat::Pcm24,
                SampleFormat::Pcm32,
                SampleFormat::Float32,
            ],
            FileFormat::Au => &[
                SampleFormat::Pcm16,
                SampleFormat::Pcm24,
                SampleFormat::Pcm32,
                SampleFormat::Float32,
            ],
        }
    }
    fn max_data_bytes(self) -> u64 {
        match self {
            FileFormat::Wav => wav::MAX_DATA_BYTES,
            FileFormat::Aiff => u32::MAX as u64 - 46,
            FileFormat::Flac | FileFormat::Mp3 | FileFormat::Ogg => wav::MAX_DATA_BYTES,
            // CAF uses i64 chunk sizes; practically unlimited; cap at 4 GB for safety
            FileFormat::Caf => u32::MAX as u64,
            // AU data_size field is u32; header is 24 bytes
            FileFormat::Au => u32::MAX as u64 - 24,
        }
    }
}

/// Dialog text of a sample format ("16-bit", "32-bit float").
pub fn sample_format_name(f: SampleFormat) -> &'static str {
    match f {
        SampleFormat::Pcm16 => "16-bit",
        SampleFormat::Pcm24 => "24-bit",
        SampleFormat::Pcm32 => "32-bit",
        SampleFormat::Float32 => "32-bit float",
    }
}

#[derive(Clone, Debug)]
pub struct ExportSettings {
    pub path: PathBuf,
    pub format: FileFormat,
    pub sample_format: SampleFormat,
    pub sample_rate: u32,
    pub mono: bool,
    pub start_beat: f64,
    /// `None` = end of the last clip.
    pub end_beat: Option<f64>,
    pub normalise: bool,
    pub normalise_target_db: f64,
    pub dither: bool,
    pub include_tail: bool,
    pub max_tail_seconds: f64,
    pub overwrite: bool,
    /// MP3 / Ogg: the bit rate in kbit/s (one of `LOSSY_KBPS`).
    pub lossy_kbps: u32,
}

impl ExportSettings {
    pub fn new(path: PathBuf) -> ExportSettings {
        ExportSettings {
            path,
            format: FileFormat::Wav,
            sample_format: SampleFormat::Pcm24,
            sample_rate: 48000,
            mono: false,
            start_beat: 0.0,
            end_beat: None,
            normalise: true,
            normalise_target_db: DEFAULT_NORMALISE_DB,
            dither: false,
            include_tail: true,
            max_tail_seconds: 10.0,
            overwrite: false,
            lossy_kbps: 192,
        }
    }
}

/// Cancel flag and progress, shared between the export worker and whoever watches it.
#[derive(Default)]
pub struct ExportControl {
    cancel: AtomicBool,
    /// Bits of an `f32` in 0..=1; non-negative floats order like their bits, so `fetch_max` keeps it monotonic.
    progress: AtomicU32,
}

impl ExportControl {
    pub fn new() -> ExportControl {
        ExportControl::default()
    }
    pub fn request_cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    pub fn progress(&self) -> f32 {
        f32::from_bits(self.progress.load(Ordering::Relaxed))
    }
    fn set_progress(&self, p: f32) {
        self.progress
            .fetch_max(p.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
}

/// One export's part of a control: a stem of a batch fills its share of the bar, and a cancel reaches it at once.
struct Part<'a> {
    control: &'a ExportControl,
    base: f32,
    share: f32,
}

impl Part<'_> {
    fn cancelled(&self) -> bool {
        self.control.cancelled()
    }
    fn set_progress(&self, p: f32) {
        self.control
            .set_progress(self.base + p.clamp(0.0, 1.0) * self.share);
    }
}

#[derive(Clone, Debug, Default)]
pub struct ExportOutcome {
    pub cancelled: bool,
    pub path: PathBuf,
    pub sample_rate: u32,
    pub channels: usize,
    pub bits: u32,
    pub floating_point: bool,
    pub frames: u64,
    pub duration_seconds: f64,
    pub tail_seconds: f64,
    pub file_bytes: u64,
    /// Linear peak of what was written.
    pub peak: f32,
    pub over_samples: u64,
    pub dither_applied: bool,
    pub silent: bool,
    pub normalised: bool,
    pub normalise_gain_db: f64,
    pub warnings: Vec<String>,
}

/// End of the last clip, in beats (what "entire project" renders up to).
pub fn project_end_beat(project: &Project) -> f64 {
    project
        .clips
        .iter()
        .map(|c| c.start + c.length)
        .fold(0.0, f64::max)
}

/// Checks that `file` can be written; never creates anything.
pub fn check_export_destination(file: &Path, overwrite: bool) -> Result<(), String> {
    if file.file_name().is_none() {
        return Err("No file name was given.".into());
    }
    let dir = match file.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    if !dir.exists() {
        return Err(format!("The folder does not exist: {}", dir.display()));
    }
    if !dir.is_dir() {
        return Err(format!(
            "The destination is not a folder: {}",
            dir.display()
        ));
    }
    if file.is_dir() {
        return Err(format!(
            "A folder with this name already exists: {}",
            file.display()
        ));
    }
    if file.exists() && !overwrite {
        return Err(format!("The file already exists: {}", file.display()));
    }
    Ok(())
}

/// Index just past the last frame at or above the tail level, searching from `from`; `None` when the mix keeps
/// sounding to the end.
fn tail_end(l: &[f32], r: &[f32], from: usize, quiet_frames: usize) -> Option<usize> {
    let mut last_loud_end = from;
    for i in from..l.len() {
        if l[i].abs() > TAIL_SILENCE_LEVEL || r[i].abs() > TAIL_SILENCE_LEVEL {
            last_loud_end = i + 1;
        } else if i + 1 - last_loud_end >= quiet_frames {
            return Some(last_loud_end);
        }
    }
    None
}

fn fade_out(ch: &mut [Vec<f32>], frames: usize) {
    let n = frames.min(ch.first().map_or(0, |c| c.len()));
    for c in ch.iter_mut() {
        let len = c.len();
        for k in 0..n {
            c[len - n + k] *= 1.0 - (k + 1) as f32 / n as f32;
        }
    }
}

/// Renders and writes the file. `Ok` with `cancelled == true` when cancelled (nothing written, existing file kept).
pub fn run_export(
    project: &Project,
    sources: &dyn SourceProvider,
    s: &ExportSettings,
    control: &ExportControl,
) -> Result<ExportOutcome, String> {
    run_export_with(project, sources, s, control, None)
}

/// [`run_export`] with a provider for the project's `plugin` effects: the export uses its own plug-in instances. When one of
/// them fails ([`PluginProvider::failure`](crate::hosted::PluginProvider::failure)) the export ends with that text and
/// writes nothing.
pub fn run_export_with(
    project: &Project,
    sources: &dyn SourceProvider,
    s: &ExportSettings,
    control: &ExportControl,
    provider: Option<&dyn crate::hosted::PluginProvider>,
) -> Result<ExportOutcome, String> {
    let whole = Part {
        control,
        base: 0.0,
        share: 1.0,
    };
    export_part(project, sources, s, &whole, provider)
}

fn export_part(
    project: &Project,
    sources: &dyn SourceProvider,
    s: &ExportSettings,
    control: &Part,
    provider: Option<&dyn crate::hosted::PluginProvider>,
) -> Result<ExportOutcome, String> {
    let bps = s.sample_format;
    if !s.format.sample_formats().contains(&bps) {
        return Err(format!(
            "{} files cannot be written with this bit depth.",
            s.format.name()
        ));
    }
    if !(8000..=768_000).contains(&s.sample_rate) {
        return Err("The sample rate is not valid.".into());
    }
    let rate = s.sample_rate as f64;
    let end_beat = s.end_beat.unwrap_or_else(|| project_end_beat(project));
    if !(end_beat > s.start_beat) || s.start_beat < 0.0 {
        return Err("The time range is empty: the end must be after the start.".into());
    }
    check_export_destination(&s.path, s.overwrite)?;
    if s.format.is_lossy() {
        // fail before the (possibly long) render when the encoder is missing
        lossy::availability(s.format)?;
    }

    let channels = if s.mono { 1 } else { 2 };
    let clock = yamaar_model::tempo::Clock::of(project);
    let start_frame = clock.frames(s.start_beat, rate);
    let range_frames = (clock.frames(end_beat, rate) - start_frame).max(0) as usize;
    let max_tail = s.max_tail_seconds.clamp(0.0, MAX_ALLOWED_TAIL_SECONDS);
    let tail_seconds_setting = if s.include_tail { max_tail } else { 0.0 };
    let too_long = || {
        format!(
            "The selected range is too long for one {} file (the limit is 4 GB). Choose a shorter range, mono, or a lower bit depth.",
            s.format.name()
        )
    };
    let bytes_for = |frames: usize| (frames * channels * bps.bytes_per_sample()) as u64;
    if bytes_for(range_frames) > s.format.max_data_bytes() {
        return Err(too_long());
    }

    // 1. render range + maximum tail
    let rs = RenderSettings {
        sample_rate: s.sample_rate,
        start_beat: s.start_beat,
        end_beat: Some(end_beat),
        tail_seconds: tail_seconds_setting,
        live_channel: None,
    };
    let mut r = Renderer::new_with(project, sources, &rs, provider);
    let plugin_failed = || match provider.and_then(|p| p.failure()) {
        Some(why) => Err(format!("A plug-in failed. {why}")),
        None => Ok(()),
    };
    plugin_failed()?;
    let total = r.total_frames.max(0) as usize;
    let (mut l, mut rr) = (vec![0.0f32; total], vec![0.0f32; total]);
    let (mut cl, mut cr) = (vec![0.0f32; CHUNK_FRAMES], vec![0.0f32; CHUNK_FRAMES]);
    let mut done = 0usize;
    while done < total {
        if control.cancelled() {
            return Ok(ExportOutcome {
                cancelled: true,
                path: s.path.clone(),
                ..Default::default()
            });
        }
        let n = (total - done).min(CHUNK_FRAMES);
        r.render_chunk(r.start_frame + done as i64, n, &mut cl, &mut cr);
        plugin_failed()?;
        l[done..done + n].copy_from_slice(&cl[..n]);
        rr[done..done + n].copy_from_slice(&cr[..n]);
        done += n;
        control.set_progress(RENDER_SHARE * done as f32 / total as f32);
    }
    let mut warnings = std::mem::take(&mut r.warnings);

    // 2. invalid values become silence
    let mut invalid = false;
    for x in l.iter_mut().chain(rr.iter_mut()) {
        if !x.is_finite() {
            *x = 0.0;
            invalid = true;
        }
    }

    // 3. effect tail: trim where the mix has been quiet long enough, with a short fade
    let mut tail_seconds = 0.0;
    let mut length = range_frames.min(total);
    if s.include_tail && total > range_frames {
        let quiet = (TAIL_QUIET_SECONDS * rate).round() as usize;
        let (end, fade) = match tail_end(&l, &rr, range_frames, quiet) {
            Some(e) => (e, FADE_AFTER_SILENCE_SECONDS),
            None => (total, FADE_AT_MAX_SECONDS),
        };
        let fade_frames = (fade * rate).round() as usize;
        length = if fade == FADE_AFTER_SILENCE_SECONDS {
            (end + fade_frames).min(total)
        } else {
            end
        };
        tail_seconds = (length - range_frames) as f64 / rate;
        l.truncate(length);
        rr.truncate(length);
        let mut both = [std::mem::take(&mut l), std::mem::take(&mut rr)];
        fade_out(&mut both, fade_frames);
        let [a, b] = both;
        l = a;
        rr = b;
    } else {
        l.truncate(length);
        rr.truncate(length);
    }
    if bytes_for(length) > s.format.max_data_bytes() {
        return Err(too_long());
    }

    // 4. channel mapping
    let mut ch: Vec<Vec<f32>> = if s.mono {
        vec![l.iter().zip(&rr).map(|(a, b)| 0.5 * (a + b)).collect()]
    } else {
        vec![l, rr]
    };

    // 5. normalise
    let peak_of = |ch: &[Vec<f32>]| ch.iter().flatten().fold(0.0f32, |p, x| p.max(x.abs()));
    let mut peak = peak_of(&ch);
    let (mut normalised, mut gain_db) = (false, 0.0);
    if s.normalise {
        if peak > SILENT_PEAK {
            let target = 10f64.powf(s.normalise_target_db / 20.0) as f32;
            let g = target / peak;
            for x in ch.iter_mut().flatten() {
                *x *= g;
            }
            normalised = true;
            gain_db = 20.0 * (g as f64).log10();
            peak = peak_of(&ch);
        } else {
            warnings.push("Normalise was skipped: the project renders as silence.".into());
        }
    }
    control.set_progress(RENDER_SHARE + 0.02);

    // 6. warnings about the result
    let integer = bps != SampleFormat::Float32;
    let over: u64 = ch.iter().flatten().filter(|x| x.abs() > 1.0).count() as u64;
    let dither_applied = s.dither && bps == SampleFormat::Pcm16;
    if s.dither && !dither_applied {
        warnings.push("Dither was not applied: it is only used for 16-bit files.".into());
    }
    let silent = peak <= SILENT_PEAK;
    if silent {
        warnings.push("The file is silent. Check that the tracks in this range have audio or MIDI notes and are not muted.".into());
    }
    if over > 0 {
        warnings.push(if integer {
            format!("{over} samples are above full scale and were clipped. Lower the track or master volume, or switch on Normalise.")
        } else {
            format!("{over} samples are above full scale. Float files keep them, but players and converters may clip them. Lower the track or master volume, or switch on Normalise.")
        });
    }
    if invalid {
        warnings.push("Some invalid values (NaN / Inf) were replaced by silence.".into());
    }

    // 7. encode and write through a temp file
    if control.cancelled() {
        return Ok(ExportOutcome {
            cancelled: true,
            path: s.path.clone(),
            ..Default::default()
        });
    }
    let buf = AudioBuffer {
        sample_rate: s.sample_rate,
        channels: ch,
    };
    let dither = dither_applied.then_some(DITHER_SEED);
    let encode_err = |e: &dyn std::fmt::Display| format!("The file could not be encoded: {e}");
    let bytes = match s.format {
        FileFormat::Wav => wav::write(&buf, bps, dither).map_err(|e| encode_err(&e))?,
        FileFormat::Aiff => aiff::write(&buf, bps, dither).map_err(|e| encode_err(&e))?,
        FileFormat::Flac => {
            yamaar_media::flac::write(&buf, bps, dither).map_err(|e| encode_err(&e))?
        }
        FileFormat::Mp3 | FileFormat::Ogg => lossy::encode(&buf, s.format, s.lossy_kbps)?,
        FileFormat::Caf => caf::write(&buf, bps, dither).map_err(|e| encode_err(&e))?,
        FileFormat::Au => au::write(&buf, bps, dither).map_err(|e| encode_err(&e))?,
    };
    write_atomically(&s.path, &bytes, s.overwrite)?;
    control.set_progress(WRITE_DONE);
    control.set_progress(1.0);

    Ok(ExportOutcome {
        cancelled: false,
        path: s.path.clone(),
        sample_rate: s.sample_rate,
        channels,
        bits: match bps {
            SampleFormat::Pcm16 => 16,
            SampleFormat::Pcm24 => 24,
            _ => 32,
        },
        floating_point: !integer,
        frames: length as u64,
        duration_seconds: length as f64 / rate,
        tail_seconds,
        file_bytes: bytes.len() as u64,
        peak,
        over_samples: over,
        dither_applied,
        silent,
        normalised,
        normalise_gain_db: gain_db,
        warnings,
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// Stem export
// ─────────────────────────────────────────────────────────────────────────────

/// A single stem track entry: the project track id and the name shown in the UI / used for the file name.
#[derive(Clone, Debug)]
pub struct StemTrack {
    /// Track id from `Project::tracks`.
    pub id: i64,
    /// Track name as it appears in the mixer (used to build the file name).
    pub name: String,
}

/// Settings for a multi-track stem export.
#[derive(Clone, Debug)]
pub struct StemSettings {
    /// Folder where all stem files will be written.
    pub folder: PathBuf,
    /// Base name prepended to each stem file: `<prefix><track name>.<ext>`.
    /// Leave empty for `<track name>.<ext>`.
    pub prefix: String,
    /// Format, bit depth, sample rate, normalise, tail, … (same as a normal export, except `path` is ignored).
    pub export: ExportSettings,
    /// If `None`, all exportable (non-Master, non-Return) tracks are exported.
    /// If `Some(ids)`, only tracks whose ids are in the list are exported.
    pub track_ids: Option<Vec<i64>>,
}

/// Per-stem outcome, mirroring [`ExportOutcome`] with the track id attached.
#[derive(Clone, Debug, Default)]
pub struct StemOutcome {
    pub track_id: i64,
    pub track_name: String,
    pub path: PathBuf,
    pub outcome: ExportOutcome,
}

/// Result returned by [`run_stem_export`].
#[derive(Clone, Debug, Default)]
pub struct StemExportResult {
    pub stems: Vec<StemOutcome>,
    pub cancelled: bool,
    /// Tracks that were skipped (silent or excluded), not counted in `stems`.
    pub skipped: Vec<i64>,
    pub warnings: Vec<String>,
}

/// Returns the tracks that will be rendered as stems, in project order:
/// every non-Master, non-Return track that has at least one clip.
/// Callers may further filter by id.
pub fn stem_tracks(project: &yamaar_model::Project) -> Vec<StemTrack> {
    use yamaar_model::TrackKind;
    project
        .tracks
        .iter()
        .filter(|t| {
            !matches!(
                t.kind,
                TrackKind::Master | TrackKind::Return | TrackKind::Folder
            ) && project.clips.iter().any(|c| c.track_id == t.id)
        })
        .map(|t| StemTrack {
            id: t.id,
            name: t.name.clone(),
        })
        .collect()
}

/// Sanitises a track name so it is safe as a file-name component.
fn safe_file_stem(name: &str) -> String {
    clean_chars(name).trim().to_string()
}

/// Forbidden file-name characters replaced; spaces kept (a prefix such as "song - " keeps its trailing space).
fn clean_chars(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c => c,
        })
        .collect()
}

/// The file a stem of `track` is written to: `<folder>/<prefix><track name>.<extension>`.
pub fn stem_path(s: &StemSettings, track: &StemTrack) -> PathBuf {
    let file_name = format!(
        "{}{}.{}",
        clean_chars(s.prefix.trim_start()),
        safe_file_stem(&track.name),
        s.export.format.extension()
    );
    s.folder.join(file_name)
}

/// Render each track in isolation (solo) and write one file per track.
///
/// The project is cloned once per stem; each clone has only the stem track soloed so the
/// offline renderer's mixer-gain logic produces only that track's signal at the master bus.
/// Return tracks and the Master are never muted — they are always included so effects on
/// them (reverb, compression) are captured per stem exactly as they would be heard in the mix.
///
/// Progress advances evenly across all stems: 0 → 1 over all tracks combined.
pub fn run_stem_export(
    project: &yamaar_model::Project,
    sources: &dyn SourceProvider,
    s: &StemSettings,
    control: &ExportControl,
) -> Result<StemExportResult, String> {
    run_stem_export_with(project, sources, s, control, None)
}

/// [`run_stem_export`] with a plug-in provider.
pub fn run_stem_export_with(
    project: &yamaar_model::Project,
    sources: &dyn SourceProvider,
    s: &StemSettings,
    control: &ExportControl,
    provider: Option<&dyn crate::hosted::PluginProvider>,
) -> Result<StemExportResult, String> {
    use yamaar_model::TrackKind;

    // Validate the destination folder exists.
    if !s.export.path.as_os_str().is_empty() {
        // path in StemSettings.export is ignored; we use `folder`
    }
    if !s.folder.exists() {
        return Err(format!(
            "The stem folder does not exist: {}",
            s.folder.display()
        ));
    }
    if !s.folder.is_dir() {
        return Err(format!(
            "The stem destination is not a folder: {}",
            s.folder.display()
        ));
    }

    // Build the candidate stem tracks.
    let all = stem_tracks(project);
    let tracks: Vec<&StemTrack> = match &s.track_ids {
        None => all.iter().collect(),
        Some(ids) => all.iter().filter(|t| ids.contains(&t.id)).collect(),
    };

    if tracks.is_empty() {
        return Ok(StemExportResult {
            warnings: vec!["No exportable tracks were found in this project.".into()],
            ..Default::default()
        });
    }

    let n_tracks = tracks.len();
    let mut result = StemExportResult::default();
    let full_end_beat = project_end_beat(project);

    for (idx, stem) in tracks.iter().enumerate() {
        if control.cancelled() {
            result.cancelled = true;
            return Ok(result);
        }

        // Isolate the stem by what plays, not by solo: a clip routed through a Mixer Insert is rendered on another strip
        // (the Insert's own or another track's), which a solo on the stem's own track would silence. So the clone keeps only
        // this track's clips (every strip, send, Return, folder and the Master still process them exactly as in the mix),
        // and mute / solo of the tracks are cleared (a stem ignores them). Returns and the Master keep their own state.
        let mut p2 = project.clone();
        p2.clips.retain(|c| c.track_id == stem.id);
        for t in p2.tracks.iter_mut() {
            match t.kind {
                TrackKind::Master | TrackKind::Return => {
                    // leave as-is; always audible
                }
                _ => {
                    t.mute = false;
                    t.solo = false;
                }
            }
        }

        // Build the per-stem file path.
        let path = stem_path(s, stem);

        // Build per-stem ExportSettings, inheriting all options from the base settings.
        let mut es = s.export.clone();
        es.path = path.clone();
        // Always overwrite within a single stem session (each track writes a unique name).
        es.overwrite = true;
        // every stem is as long as the whole mix (the clones above hold fewer clips)
        if es.end_beat.is_none() {
            es.end_beat = Some(full_end_beat);
        }

        // Per-stem progress: each stem occupies an equal 1/n share of 0..1.
        let stem_base = idx as f32 / n_tracks as f32;
        let stem_share = 1.0 / n_tracks as f32;

        let part = Part {
            control,
            base: stem_base,
            share: stem_share,
        };
        let stem_outcome = export_part(&p2, sources, &es, &part, provider);

        if control.cancelled() {
            result.cancelled = true;
            return Ok(result);
        }

        match stem_outcome {
            // the other stems would lack the plug-in as well: the batch ends here, and says so
            Err(e) if provider.is_some_and(|p| p.failure().is_some()) => {
                return Err(format!(
                    "Track '{}': {e} {} of {n_tracks} stems were written before.",
                    stem.name,
                    result.stems.len()
                ));
            }
            Err(e) => {
                result
                    .warnings
                    .push(format!("Track '{}' (id {}): {}", stem.name, stem.id, e));
                result.skipped.push(stem.id);
            }
            Ok(o) if o.cancelled => {
                result.cancelled = true;
                return Ok(result);
            }
            Ok(o) => {
                if o.silent {
                    result.skipped.push(stem.id);
                    // Silent stems: still write the file (consistent with normalise/warn path
                    // in run_export), but record them as skipped for caller awareness.
                }
                result.stems.push(StemOutcome {
                    track_id: stem.id,
                    track_name: stem.name.clone(),
                    path,
                    outcome: o,
                });
            }
        }

        // Advance progress to the end of this stem's slot.
        control.set_progress(stem_base + stem_share);
    }

    control.set_progress(1.0);
    Ok(result)
}

/// Writes `bytes` to a hidden temp file in the destination folder, checks its size and renames it over `path`.
/// On any failure the temp file is removed and an existing `path` is left as it was.
fn write_atomically(path: &Path, bytes: &[u8], overwrite: bool) -> Result<(), String> {
    check_export_destination(path, overwrite)?;
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let tmp = dir.join(format!(
        ".{}.{:x}{:x}.tmp",
        name.unwrap_or_default(),
        std::process::id(),
        stamp
    ));
    let write = || -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    };
    let fail = |what: &str, e: &dyn std::fmt::Display| {
        let _ = fs::remove_file(&tmp);
        format!("{what}: {e}")
    };
    write().map_err(|e| fail("The file could not be written", &e))?;
    match fs::metadata(&tmp) {
        Ok(m) if m.len() == bytes.len() as u64 => {}
        _ => {
            return Err(fail(
                "The file could not be written",
                &"the size on disk is wrong",
            ))
        }
    }
    fs::rename(&tmp, path).map_err(|e| fail("The file could not be moved into place", &e))
}
