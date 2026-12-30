//! The texts the Render page shows after an export (`RenderPanel::showOutcome`): the state line and the summary box.

use std::path::Path;

use yamaar_engine::export::{sample_format_name, ExportOutcome, ExportSettings, StemExportResult};
use yamaar_ui::dashboard::ExportRecord;

pub const STATE_DONE: &str = "Done. The file was written.";
pub const STATE_DONE_STEMS: &str = "Done. The stem files were written.";
pub const STATE_DONE_WARNINGS: &str = "Done, with warnings (see below).";
pub const STATE_CANCELLED: &str = "Cancelled. No file was written.";
pub const STATE_FAILED: &str = "Failed. See the details below.";

/// Minutes, seconds and hundredths: "1:05.25".
pub fn duration_text(seconds: f64) -> String {
    let cs = (seconds.max(0.0) * 100.0).round() as u64;
    format!("{}:{:02}.{:02}", cs / 6000, cs / 100 % 60, cs % 100)
}

pub fn size_text(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{} KB", bytes.div_ceil(1024))
    }
}

pub fn peak_text(o: &ExportOutcome) -> String {
    if o.silent || o.peak <= 0.0 {
        "silent".into()
    } else {
        format!("{:.1} dBFS", 20.0 * (o.peak as f64).log10())
    }
}

/// "WAV, 24-bit PCM, 48000 Hz, stereo".
pub fn format_text(s: &ExportSettings, o: &ExportOutcome) -> String {
    let stereo = if o.channels == 1 { "mono" } else { "stereo" };
    if s.format.is_lossy() {
        return format!(
            "{}, {} kbps, {} Hz, {stereo}",
            s.format.name(),
            s.lossy_kbps,
            o.sample_rate
        );
    }
    let depth = sample_format_name(s.sample_format);
    let kind = if o.floating_point { "" } else { " PCM" };
    format!(
        "{}, {depth}{kind}, {} Hz, {stereo}",
        s.format.name(),
        o.sample_rate
    )
}

/// What the Dashboard's Last Export card keeps of a finished mix export: the file, format and duration of a success,
/// or the error of a failure. A cancelled export is not kept.
pub fn export_record(
    result: &Result<ExportOutcome, String>,
    s: &ExportSettings,
    when: u64,
) -> Option<ExportRecord> {
    match result {
        Ok(o) if o.cancelled => None,
        Ok(o) => Some(ExportRecord {
            file: o.path.display().to_string(),
            format: format_text(s, o),
            seconds: o.duration_seconds,
            ok: true,
            error: String::new(),
            when,
        }),
        Err(e) => Some(ExportRecord {
            file: String::new(),
            format: String::new(),
            seconds: 0.0,
            ok: false,
            error: e.clone(),
            when,
        }),
    }
}

/// What the Last Export card keeps of a finished stem batch: the folder that holds the stem files, how many there are, and
/// the length of the longest. Nothing is kept for a cancelled batch, or when no stem file was written (then there is no
/// folder), so "Show in folder" always has a folder to open.
pub fn stem_batch_record(
    folder: Option<&Path>,
    stem_seconds: &[f64],
    cancelled: bool,
    when: u64,
) -> Option<ExportRecord> {
    let folder = folder?;
    if cancelled || stem_seconds.is_empty() {
        return None;
    }
    Some(ExportRecord {
        file: folder.display().to_string(),
        format: format!("{} stem file(s)", stem_seconds.len()),
        seconds: stem_seconds.iter().copied().fold(0.0, f64::max),
        ok: true,
        error: String::new(),
        when,
    })
}

/// (state line, summary box) of a finished export.
pub fn describe(result: &Result<ExportOutcome, String>, s: &ExportSettings) -> (String, String) {
    let o = match result {
        Err(e) => return (STATE_FAILED.into(), format!("Export failed:\n{e}")),
        Ok(o) if o.cancelled => return (STATE_CANCELLED.into(), String::new()),
        Ok(o) => o,
    };
    let mut lines = vec![
        format!("File: {}", o.path.display()),
        format!("Format: {}", format_text(s, o)),
        format!("Duration: {}", duration_text(o.duration_seconds)),
        format!("Size: {}", size_text(o.file_bytes)),
        format!("Peak: {}", peak_text(o)),
    ];
    if o.tail_seconds > 0.0 {
        lines.push(format!("Effect tail: {:.2} s", o.tail_seconds));
    }
    if o.normalised {
        lines.push(format!("Normalised: {:+.1} dB", o.normalise_gain_db));
    }
    for w in &o.warnings {
        lines.push(format!("Warning: {w}"));
    }
    let state = if o.warnings.is_empty() {
        STATE_DONE
    } else {
        STATE_DONE_WARNINGS
    };
    (state.into(), lines.join("\n"))
}

/// (state line, summary box) of a finished stem export: one line per written file, then every warning.
pub fn describe_stems(
    result: &Result<StemExportResult, String>,
    s: &ExportSettings,
) -> (String, String) {
    let r = match result {
        Err(e) => return (STATE_FAILED.into(), format!("Export failed:\n{e}")),
        Ok(r) if r.cancelled => {
            let n = r.stems.len();
            return (
                "Cancelled. Stems already written were kept.".into(),
                if n == 0 {
                    String::new()
                } else {
                    format!("{n} stem file(s) were written before the cancel.")
                },
            );
        }
        Ok(r) => r,
    };
    let mut lines = vec![format!("{} stem file(s) written.", r.stems.len())];
    for st in &r.stems {
        let silent = if st.outcome.silent { " (silent)" } else { "" };
        lines.push(format!(
            "{}: {} - {}, {}, peak {}{silent}",
            st.track_name,
            st.path.display(),
            format_text(s, &st.outcome),
            size_text(st.outcome.file_bytes),
            peak_text(&st.outcome)
        ));
        for w in &st.outcome.warnings {
            lines.push(format!("Warning ({}): {w}", st.track_name));
        }
    }
    for w in &r.warnings {
        lines.push(format!("Warning: {w}"));
    }
    let clean = r.warnings.is_empty() && r.stems.iter().all(|x| x.outcome.warnings.is_empty());
    (
        if clean {
            STATE_DONE_STEMS
        } else {
            STATE_DONE_WARNINGS
        }
        .into(),
        lines.join("\n"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use yamaar_media::SampleFormat;

    fn outcome() -> ExportOutcome {
        ExportOutcome {
            path: PathBuf::from("/m/a.wav"),
            sample_rate: 48000,
            channels: 2,
            bits: 24,
            duration_seconds: 65.254,
            file_bytes: 3_000_000,
            peak: 0.9886,
            ..Default::default()
        }
    }

    fn settings() -> ExportSettings {
        ExportSettings::new(PathBuf::from("/m/a.wav"))
    }

    #[test]
    fn small_texts() {
        assert_eq!(duration_text(65.254), "1:05.25");
        assert_eq!(duration_text(0.0), "0:00.00");
        assert_eq!(size_text(3_000_000), "2.9 MB");
        assert_eq!(size_text(1500), "2 KB");
    }

    #[test]
    fn done_summary_lists_the_facts() {
        let mut o = outcome();
        o.normalised = true;
        o.normalise_gain_db = -1.25;
        o.tail_seconds = 2.5;
        let (state, sum) = describe(&Ok(o), &settings());
        assert_eq!(state, STATE_DONE);
        assert_eq!(
            sum,
            "File: /m/a.wav\nFormat: WAV, 24-bit PCM, 48000 Hz, stereo\nDuration: 1:05.25\nSize: 2.9 MB\nPeak: -0.1 dBFS\nEffect tail: 2.50 s\nNormalised: -1.2 dB"
        );
    }

    #[test]
    fn warnings_change_the_state_and_float_has_no_pcm() {
        let mut o = outcome();
        o.floating_point = true;
        o.silent = true;
        o.warnings = vec!["x".into()];
        let mut s = settings();
        s.sample_format = SampleFormat::Float32;
        let (state, sum) = describe(&Ok(o), &s);
        assert_eq!(state, STATE_DONE_WARNINGS);
        assert!(sum.contains("Format: WAV, 32-bit float, 48000 Hz, stereo"));
        assert!(sum.contains("Peak: silent") && sum.ends_with("Warning: x"));
    }

    #[test]
    fn cancelled_and_failed() {
        let o = ExportOutcome {
            cancelled: true,
            ..Default::default()
        };
        assert_eq!(
            describe(&Ok(o), &settings()),
            (STATE_CANCELLED.into(), String::new())
        );
        assert_eq!(
            describe(&Err("boom".into()), &settings()),
            (STATE_FAILED.into(), "Export failed:\nboom".into())
        );
    }
}

#[cfg(test)]
mod stem_record_tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn a_finished_stem_batch_is_kept_by_its_folder_count_and_longest_stem() {
        let folder = PathBuf::from("/music/stems-out");
        let rec = stem_batch_record(Some(&folder), &[3.5, 12.25, 7.0], false, 42).unwrap();
        assert_eq!(rec.file, "/music/stems-out");
        assert_eq!(rec.format, "3 stem file(s)");
        assert_eq!(rec.seconds, 12.25, "the longest stem");
        assert!(rec.ok && rec.error.is_empty());
        assert_eq!(rec.when, 42);
    }

    #[test]
    fn a_cancelled_batch_is_not_kept() {
        let folder = PathBuf::from("/music/stems-out");
        assert!(stem_batch_record(Some(&folder), &[1.0], true, 1).is_none());
    }

    #[test]
    fn a_batch_with_no_stem_file_has_no_folder_and_is_not_kept() {
        assert!(stem_batch_record(None, &[], false, 1).is_none());
        assert!(stem_batch_record(None, &[1.0], false, 1).is_none());
    }

    #[test]
    fn a_batch_with_no_stems_is_not_kept_even_with_a_folder() {
        let folder = PathBuf::from("/music/stems-out");
        assert!(stem_batch_record(Some(&folder), &[], false, 1).is_none());
    }
}
