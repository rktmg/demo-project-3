//! Recording through the whole application from a microphone of a REAL sound server (PulseAudio, PipeWire) that is unplugged in
//! the middle. The devices are virtual: this proves what the servers and the application do together, not anything about sound
//! cards. Skipped with a message where the servers are not installed.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use yamaar_app::device_host::DeviceHost;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::linux::LinuxBackend;
use yamaar_audio_io::*;
use yamaar_midi_io::scripted::Scripted;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::settings::SettingsRequest as R;

#[path = "../../yamaar-audio-io/tests/support/servers.rs"]
mod servers;
use servers::*;

const RECORD: (f32, f32) = (518.0 + 17.0, 9.0 + 17.0);

struct Loud(f32, u64);
impl AudioCallback for Loud {
    fn process(&mut self, out: &mut [f32], ch: usize) {
        for f in out.chunks_mut(ch) {
            f.fill((self.1 as f32 * 0.05).sin() * self.0);
            self.1 += 1;
        }
    }
}

fn wavs(d: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            v.extend(wavs(&p));
        } else if p.extension().is_some_and(|x| x == "wav") {
            v.push(p);
        }
    }
    v
}

fn run(sh: &mut StudioShell, what: &str, mut done: impl FnMut(&mut StudioShell) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done(sh) {
        assert!(
            Instant::now() < end,
            "timed out: {what}; {}",
            sh.app.studio.status_message
        );
        sh.pump(Some(Duration::ZERO));
        std::thread::sleep(Duration::from_millis(8));
    }
}

/// `mic_a` hears a loud tone, `mic_b` (the system's default) a quiet one.
fn the_take_holds_only_the_chosen_microphone(server: &Server, monitor: bool) {
    two_microphones();
    let b = LinuxBackend::new();
    let tone = |id: &str, level: f32| {
        let mut o = b
            .open_output(Some(id), StreamConfig::default(), Box::new(Loud(level, 0)))
            .unwrap();
        o.start().unwrap();
        o
    };
    let _tones = (tone("pulse:a", 0.8), tone("pulse:b", 0.2));
    let dir = server.dir.join("project");
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.install_devices(DeviceHost::with_backends(
        Box::new(LinuxBackend::new()),
        Box::new(Scripted::new()),
        Some(dir.join("cfg")),
    ));
    let choose = |sh: &mut StudioShell, id: &str| {
        let h = sh.devices().unwrap();
        let rows = h.audio.rows(Direction::Input);
        let i = rows.iter().position(|r| r.id.as_deref() == Some(id));
        sh.app.studio.settings.requests.push(R::SetInput(i));
        sh.pump_settings();
        let now = &sh.devices().unwrap().audio.wanted.input;
        assert_eq!(now.as_deref(), Some(id));
    };
    choose(&mut sh, "pulse:mic_a");
    let mut p = Project::new("real", "Real");
    let mut vox = Track::new(1, "Vox", TrackKind::Audio);
    vox.armed = true;
    vox.monitor_input = monitor;
    vox.input_channel = 0;
    p.tracks = vec![vox, Track::new(2, "Master", TrackKind::Master)];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    if monitor {
        run(&mut sh, "monitoring", |sh| {
            sh.app.studio.settings.audio.input_open.is_some()
        });
    }
    sh.app.mouse_down(RECORD.0, RECORD.1);
    sh.app.mouse_up_at(Some(RECORD));
    sh.pump(Some(Duration::ZERO));
    assert!(sh.is_recording(), "{}", sh.app.studio.status_message);
    let t = Instant::now();
    run(&mut sh, "three seconds", |_| {
        t.elapsed() > Duration::from_secs(3)
    });
    unplug("mic_a");
    run(&mut sh, "the recording ends by itself", |sh| {
        !sh.is_recording()
    });
    let said = sh.app.studio.status_message.clone();
    assert!(said.contains("Recorded 1 take"), "{said}");
    assert!(said.contains("disconnected"), "{said}");
    assert_eq!(sh.project().unwrap().clips.len(), 1);
    let files = wavs(&dir);
    assert_eq!(files.len(), 1);
    let w = yamaar_media::wav::read(&std::fs::read(&files[0]).unwrap()).unwrap();
    // peak of every 10 ms: loud from the first sound to the end, never the level of the other microphone
    let peaks: Vec<f32> = w.channels[0]
        .as_chunks::<480>()
        .0
        .iter()
        .map(|c| c.iter().fold(0.0f32, |a, b| a.max(b.abs())))
        .collect();
    let loud = peaks.iter().filter(|p| **p > 0.7).count();
    assert!(loud > 100, "{loud} of {} loud", peaks.len());
    let other = peaks.iter().filter(|p| (0.15..0.25).contains(*p)).count();
    assert_eq!(other, 0, "the other microphone is in the take: {peaks:?}");
    // some time later: nothing is open, and the page says what is wrong
    let t = Instant::now();
    run(&mut sh, "a while", |_| t.elapsed() > Duration::from_secs(2));
    let a = &sh.app.studio.settings.audio;
    assert_eq!(a.input_open, None);
    assert!(
        a.input_name().ends_with("(not connected)"),
        "{}",
        a.input_name()
    );
    // the other one is used when somebody chooses it
    choose(&mut sh, "pulse:mic_b");
    if monitor {
        run(&mut sh, "the other microphone", |sh| {
            sh.app.studio.settings.audio.input_open.is_some()
        });
    }
}

#[test]
fn pulseaudio_an_unplugged_microphone_ends_the_take() {
    let _one = alone();
    if !installed("pulseaudio") || !installed("pactl") {
        return;
    }
    the_take_holds_only_the_chosen_microphone(&pulseaudio(), false);
}

#[test]
fn pulseaudio_the_same_while_the_input_is_monitored() {
    let _one = alone();
    if !installed("pulseaudio") || !installed("pactl") {
        return;
    }
    the_take_holds_only_the_chosen_microphone(&pulseaudio(), true);
}

#[test]
fn pipewire_an_unplugged_microphone_ends_the_take() {
    let _one = alone();
    if let Some(server) = pipewire() {
        the_take_holds_only_the_chosen_microphone(&server, false);
    }
}
