//! MP3 and Ogg Vorbis through the `ffmpeg` program. No codec library is linked and no encoder is shipped (LAME and
//! libvorbis have their own licences, and ffmpeg builds differ in theirs): the user's own installation is used, found
//! through `YAMAAR_FFMPEG` or the `PATH`. Without it, or without the needed encoder, the export fails with a message that
//! says what to install. FLAC, WAV and AIFF never need it.

use super::FileFormat;
use std::path::{Path, PathBuf};
use yamaar_core::process::quiet;
use yamaar_media::{wav, AudioBuffer, SampleFormat};

/// The ffmpeg program: `YAMAAR_FFMPEG` when set, else the first `ffmpeg` (`ffmpeg.exe`) on the `PATH`.
pub fn find_ffmpeg(
    path_var: Option<&std::ffi::OsStr>,
    explicit: Option<&std::ffi::OsStr>,
) -> Option<PathBuf> {
    if let Some(e) = explicit {
        let p = PathBuf::from(e);
        return p.is_file().then_some(p);
    }
    let names: &[&str] = if cfg!(windows) {
        &["ffmpeg.exe"]
    } else {
        &["ffmpeg"]
    };
    std::env::split_paths(path_var?)
        .flat_map(|d| names.iter().map(move |n| d.join(n)))
        .find(|p| p.is_file())
}

fn encoder_name(f: FileFormat) -> &'static str {
    if f == FileFormat::Mp3 {
        "libmp3lame"
    } else {
        "libvorbis"
    }
}

/// Whether `ffmpeg` lists the encoder `name`.
fn has_encoder(ffmpeg: &Path, name: &str) -> bool {
    quiet(ffmpeg)
        .args(["-hide_banner", "-encoders"])
        .output()
        .is_ok_and(|o| {
            String::from_utf8_lossy(&o.stdout)
                .split_whitespace()
                .any(|w| w == name)
        })
}

/// Can `format` be written on this computer, and if not, why not.
pub fn availability(format: FileFormat) -> Result<(), String> {
    let name = format.name();
    let ffmpeg = find_ffmpeg(
        std::env::var_os("PATH").as_deref(),
        std::env::var_os("YAMAAR_FFMPEG").as_deref(),
    )
    .ok_or_else(|| {
        format!(
            "{name} export needs the ffmpeg program, which was not found on this computer. Install ffmpeg (ffmpeg.org) or set YAMAAR_FFMPEG to its path, or export WAV, AIFF or FLAC instead."
        )
    })?;
    if !has_encoder(&ffmpeg, encoder_name(format)) {
        return Err(format!(
            "The ffmpeg at {} has no {} encoder ({}). Install a build that includes it, or export WAV, AIFF or FLAC instead.",
            ffmpeg.display(),
            name,
            encoder_name(format)
        ));
    }
    Ok(())
}

/// MP3 uses the bit rate; Vorbis uses its quality scale (q4 ~ 128, q6 ~ 192, q8 ~ 256, q9 ~ 320 kbit/s nominal), because
/// libvorbis refuses some fixed bit rates at some sample rates (found by the 96 kHz test).
fn rate_control(format: FileFormat, kbps: u32) -> Vec<String> {
    if format == FileFormat::Mp3 {
        return vec!["-b:a".into(), format!("{kbps}k")];
    }
    let q = match kbps {
        128 => "4",
        192 => "6",
        256 => "8",
        _ => "9",
    };
    vec!["-q:a".into(), q.into()]
}

/// Encodes `buf` as MP3 / Ogg Vorbis at `kbps` and returns the file's bytes.
pub fn encode(buf: &AudioBuffer, format: FileFormat, kbps: u32) -> Result<Vec<u8>, String> {
    debug_assert!(format.is_lossy());
    if !super::LOSSY_KBPS.contains(&kbps) {
        return Err(format!("{kbps} kbps is not an offered bit rate."));
    }
    if format == FileFormat::Mp3 && buf.sample_rate > 48000 {
        return Err(
            "MP3 holds sample rates up to 48 kHz: choose 44.1 or 48 kHz for this file.".into(),
        );
    }
    availability(format)?;
    let ffmpeg = find_ffmpeg(
        std::env::var_os("PATH").as_deref(),
        std::env::var_os("YAMAAR_FFMPEG").as_deref(),
    )
    .ok_or("ffmpeg disappeared")?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let dir = std::env::temp_dir().join(format!("yamaar-lossy-{}-{stamp:x}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("No temporary folder: {e}"))?;
    let result = (|| {
        let input = dir.join("in.wav");
        let output = dir.join(format!("out.{}", format.extension()));
        let bytes = wav::write(buf, SampleFormat::Pcm24, None).map_err(|e| e.to_string())?;
        std::fs::write(&input, bytes).map_err(|e| format!("No temporary file: {e}"))?;
        let out = quiet(&ffmpeg)
            .args(["-v", "error", "-y", "-i"])
            .arg(&input)
            .args(["-vn", "-c:a", encoder_name(format)])
            .args(rate_control(format, kbps))
            .arg("-f")
            .arg(if format == FileFormat::Mp3 {
                "mp3"
            } else {
                "ogg"
            })
            .arg(&output)
            .output()
            .map_err(|e| format!("ffmpeg could not be started: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "ffmpeg failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        let data = std::fs::read(&output).map_err(|e| format!("ffmpeg wrote no file: {e}"))?;
        if data.is_empty() {
            return Err("ffmpeg wrote an empty file.".into());
        }
        Ok(data)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result.map_err(|e| format!("The file could not be encoded: {e}"))
}

#[cfg(all(test, unix))] // the tests use Unix file permissions (CR-2: not built on Windows)
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn tone(rate: u32) -> AudioBuffer {
        let mut b = AudioBuffer::new(rate, 2, rate as usize); // one second
        for i in 0..b.frames() {
            let v = 0.4 * (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin();
            b.channels[0][i] = v;
            b.channels[1][i] = v * 0.5;
        }
        b
    }

    fn ffmpeg_here() -> bool {
        find_ffmpeg(std::env::var_os("PATH").as_deref(), None).is_some()
    }

    #[test]
    fn a_missing_ffmpeg_gives_a_message_that_says_what_to_do() {
        let none = std::ffi::OsString::from("/nonexistent-yamaar-dir");
        assert!(find_ffmpeg(Some(&none), None).is_none());
        assert!(find_ffmpeg(Some(&none), Some(std::ffi::OsStr::new("/nope/ffmpeg"))).is_none());
        // a program that exists but lists no encoders
        let d = std::env::temp_dir().join(format!("yamaar-fake-ffmpeg-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let fake = d.join("ffmpeg");
        std::fs::write(&fake, "#!/bin/sh\necho ' A....D pcm_s16le'\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(!has_encoder(&fake, "libmp3lame"));
        assert!(has_encoder(&fake, "pcm_s16le"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn bad_requests_are_refused_before_ffmpeg_is_asked() {
        assert!(encode(&tone(8000), FileFormat::Mp3, 100)
            .unwrap_err()
            .contains("not an offered"));
        assert!(encode(&tone(96000), FileFormat::Mp3, 192)
            .unwrap_err()
            .contains("48 kHz"));
    }

    /// Decodes the result with ffmpeg and checks rate, channels, duration and that it carries the tone (not silence).
    #[test]
    fn mp3_and_ogg_files_decode_to_the_audio_that_was_exported() {
        if !ffmpeg_here()
            || availability(FileFormat::Mp3).is_err()
            || availability(FileFormat::Ogg).is_err()
        {
            eprintln!("NOT VERIFIED: ffmpeg with libmp3lame and libvorbis is not installed here");
            return;
        }
        for (fmt, rate, kbps) in [
            (FileFormat::Mp3, 44100u32, 128u32),
            (FileFormat::Mp3, 48000, 320),
            (FileFormat::Ogg, 44100, 192),
            (FileFormat::Ogg, 96000, 256),
        ] {
            let bytes = encode(&tone(rate), fmt, kbps).unwrap();
            let d = std::env::temp_dir().join(format!(
                "yamaar-lossy-t-{}-{rate}-{kbps}",
                std::process::id()
            ));
            std::fs::create_dir_all(&d).unwrap();
            let f = d.join(format!("t.{}", fmt.extension()));
            std::fs::write(&f, &bytes).unwrap();
            let out = quiet("ffmpeg")
                .args(["-v", "error", "-i"])
                .arg(&f)
                .args(["-f", "s16le", "-ac", "2", "-"])
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let pcm: Vec<i16> = out
                .stdout
                .chunks(2)
                .map(|c| i16::from_le_bytes([c[0], c[1]]))
                .collect();
            let frames = pcm.len() / 2;
            // about one second (encoders add a little padding)
            assert!(
                (frames as f64 - rate as f64).abs() < rate as f64 * 0.12,
                "{fmt:?} {rate}: {frames} frames"
            );
            let peak = pcm
                .iter()
                .step_by(2)
                .map(|v| v.unsigned_abs())
                .max()
                .unwrap();
            assert!(
                (10_000..16_500).contains(&peak),
                "{fmt:?}: left peak {peak} should be near 0.4 of full scale"
            );
            let peak_r = pcm
                .iter()
                .skip(1)
                .step_by(2)
                .map(|v| v.unsigned_abs())
                .max()
                .unwrap();
            assert!(
                peak_r < peak && peak_r > 4_000,
                "right channel is about half as loud: {peak_r} vs {peak}"
            );
            let _ = std::fs::remove_dir_all(&d);
        }
    }
}
