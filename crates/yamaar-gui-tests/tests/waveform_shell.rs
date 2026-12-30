//! Sample-preview waveform through the real shell (sidebar completion, part B).
//!
//! The decode runs on a worker thread inside `StudioShell`; these tests pump the shell until the result arrives. They say
//! NOTHING about audible preview (no sound card is used): the waveform is independent of playback and is checked against
//! the samples written into real files.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_media::{wav, AudioBuffer, SampleFormat};
use yamaar_ui::browser::PreviewRequest;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yamaar-wave-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn play(sh: &mut StudioShell, file: &std::path::Path) {
    let f = file.to_string_lossy().to_string();
    sh.app.studio.browser.player.file = f.clone();
    sh.app.preview_requests.push(PreviewRequest::Play(f));
}

/// Pumps until the card has a waveform or a note other than "decoding…", or the time is up.
fn settle(sh: &mut StudioShell, file: &std::path::Path) {
    let f = file.to_string_lossy().to_string();
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(10) {
        sh.pump(Some(Duration::from_millis(5)));
        let p = &sh.app.studio.browser.player;
        if p.peaks_file == f {
            return;
        }
    }
    panic!("the waveform never arrived");
}

fn write_wav(path: &std::path::Path, spike: f32) {
    let mut b = AudioBuffer::new(8000, 1, 8000);
    for i in 0..8000 {
        b.channels[0][i] = if i == 6000 { spike } else { 0.05 };
    }
    std::fs::write(path, wav::write(&b, SampleFormat::Float32, None).unwrap()).unwrap();
}

#[test]
fn a_real_wav_gives_its_real_peaks_without_blocking() {
    let d = dir("real");
    let f = d.join("spike.wav");
    write_wav(&f, 0.9);
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    play(&mut sh, &f);
    let t = Instant::now();
    sh.pump(Some(Duration::from_millis(0)));
    assert!(
        t.elapsed() < Duration::from_millis(500),
        "the pump must not wait for the decode"
    );
    settle(&mut sh, &f);
    let p = &sh.app.studio.browser.player;
    assert!(p.peaks_note.is_empty(), "{}", p.peaks_note);
    let max = p.peaks.iter().map(|x| x.1).fold(0.0f32, f32::max);
    assert!((max - 0.9).abs() < 1e-4, "peak {max}");
    // the spike is at 6000/8000 = 75 % of the file
    let at = p.peaks.iter().position(|x| x.1 > 0.8).unwrap() as f32 / p.peaks.len() as f32;
    assert!((at - 0.75).abs() < 0.01, "{at}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn corrupt_missing_and_undecodable_files_say_so_instead_of_drawing_a_fake_wave() {
    let d = dir("bad");
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    let corrupt = d.join("corrupt.wav");
    std::fs::write(&corrupt, b"RIFF....WAVEjunkjunkjunk").unwrap();
    let missing = d.join("missing.wav");
    let mp3 = d.join("song.mp3");
    std::fs::write(&mp3, b"ID3\x03\x00\x00\x00\x00\x00\x00").unwrap();
    for f in [&corrupt, &missing, &mp3] {
        play(&mut sh, f);
        settle(&mut sh, f);
        let p = &sh.app.studio.browser.player;
        assert!(p.peaks.is_empty(), "{f:?} must not get a waveform");
        assert!(
            !p.peaks_note.is_empty() && p.peaks_note != "decoding…",
            "{f:?}: {:?}",
            p.peaks_note
        );
    }
    // MP3 is decoded now: a file that is not one says so by its format name
    assert!(sh.app.studio.browser.player.peaks_note.contains("MP3"));
    // the shell keeps working: a good file afterwards decodes normally
    let good = d.join("ok.wav");
    write_wav(&good, 0.5);
    play(&mut sh, &good);
    settle(&mut sh, &good);
    assert!(!sh.app.studio.browser.player.peaks.is_empty());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn switching_samples_never_shows_the_previous_samples_waveform() {
    let d = dir("switch");
    let (a, b) = (d.join("a.wav"), d.join("b.wav"));
    write_wav(&a, 0.9);
    write_wav(&b, 0.3);
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    play(&mut sh, &a);
    play(&mut sh, &b); // before A's result is read
    settle(&mut sh, &b);
    for _ in 0..50 {
        sh.pump(Some(Duration::from_millis(2)));
    }
    let p = &sh.app.studio.browser.player;
    assert_eq!(p.peaks_file, b.to_string_lossy());
    let max = p.peaks.iter().map(|x| x.1).fold(0.0f32, f32::max);
    assert!(
        (max - 0.3).abs() < 1e-4,
        "peak {max} belongs to the wrong file"
    );
    let _ = std::fs::remove_dir_all(&d);
}
