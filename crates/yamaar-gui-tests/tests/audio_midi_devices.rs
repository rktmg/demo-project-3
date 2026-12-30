//! Audio / MIDI device system driven through the real shell (checkpoint 08av).
//!
//! AUTOMATED tests only. The audio back-end here is `ManualBackend` and the MIDI back-end is `Scripted`: both are test
//! doubles that report exactly what a test puts in them. They prove the wiring (selection -> stream, persistence,
//! hot-plug, armed routing, note release) and say NOTHING about real sound cards or MIDI keyboards. Physical-hardware
//! results are recorded separately (docs/evidence/08av/HARDWARE.md); none exist for this checkpoint.
//! The Settings pages of the original were never captured, so no visual comparison is made here.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use yamaar_app::device_host::DeviceHost;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_audio_io::{
    AudioBackend, AudioCallback, AudioResult, Capabilities, DeviceInfo, OutputStream, StreamConfig,
};
use yamaar_midi_io::scripted::Scripted;
use yamaar_ui::settings::SettingsRequest as R;

/// ManualBackend whose device list and failures can change while the shell holds it (hot-plug, a device that refuses).
#[derive(Clone)]
struct Hot(Arc<Mutex<ManualBackend>>, Arc<Mutex<Vec<String>>>);

impl AudioBackend for Hot {
    fn name(&self) -> &'static str {
        "manual"
    }
    fn list_devices(&self) -> AudioResult<Vec<DeviceInfo>> {
        self.0.lock().unwrap().list_devices()
    }
    fn capabilities(&self, id: Option<&str>) -> AudioResult<Capabilities> {
        self.0.lock().unwrap().capabilities(id)
    }
    fn open_output(
        &self,
        id: Option<&str>,
        c: StreamConfig,
        cb: Box<dyn AudioCallback>,
    ) -> AudioResult<Box<dyn OutputStream>> {
        if id.is_some_and(|i| self.1.lock().unwrap().iter().any(|f| f == i)) {
            return Err(yamaar_audio_io::AudioError::DeviceNotFound(format!(
                "{} refused to open",
                id.unwrap()
            )));
        }
        self.0.lock().unwrap().open_output(id, c, cb)
    }
}

struct Rig {
    sh: StudioShell,
    audio: Hot,
    midi: Scripted,
    dir: PathBuf,
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yamaar-devices-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn rig(name: &str) -> Rig {
    let dir = tmp(name);
    let audio = Hot(
        Arc::new(Mutex::new(ManualBackend::default())),
        Arc::default(),
    );
    let midi = Scripted::new();
    midi.add_input("k", "Keystation");
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.install_devices(DeviceHost::with_backends(
        Box::new(audio.clone()),
        Box::new(midi.clone()),
        Some(dir.clone()),
    ));
    Rig {
        sh,
        audio,
        midi,
        dir,
    }
}

impl Rig {
    /// One whole frame of the shell (engine poll, devices, settings), as the window loop runs it.
    fn frame(&mut self) {
        self.sh.pump(Some(std::time::Duration::ZERO));
    }
    fn host(&self) -> &DeviceHost {
        self.sh.devices().unwrap()
    }
    fn running(&self) -> Option<(Option<String>, u32, u32)> {
        self.host()
            .running()
            .map(|r| (r.setup.device.clone(), r.setup.sample_rate, r.setup.buffer))
    }
    fn request(&mut self, r: R) {
        self.sh.app.studio.settings.requests.push(r);
        self.sh.pump_settings();
    }
    /// Audio the live engine produces now (the stream of the last open).
    fn pull(&self, frames: usize) -> Vec<f32> {
        let cb = self
            .audio
            .0
            .lock()
            .unwrap()
            .last
            .lock()
            .unwrap()
            .clone()
            .expect("a stream was opened");
        let mut out = vec![0.0f32; frames * 2];
        let mut done = 0;
        while done < frames {
            let n = 256.min(frames - done);
            cb.lock()
                .unwrap()
                .process(&mut out[done * 2..(done + n) * 2], 2);
            done += n;
        }
        out
    }
    fn arm_midi_track(&mut self, on: bool) {
        let t = self
            .sh
            .app
            .studio
            .tracks
            .iter_mut()
            .find(|t| t.kind == yamaar_ui::arrangement::RowKind::Midi)
            .expect("the demo has a MIDI track");
        t.header.armed = on;
    }
    fn enable_keyboard(&mut self) {
        self.sh
            .app
            .studio
            .settings
            .keyboard
            .set_enabled(true, &mut |_, _, _| true);
    }
}

fn peak(v: &[f32]) -> f32 {
    v.iter().fold(0.0, |a, b| a.max(b.abs()))
}

// ---- audio device discovery, selection, validation ----

#[test]
fn the_audio_page_lists_what_the_backend_reports_and_nothing_else() {
    let r = rig("list");
    let a = &r.sh.app.studio.settings.audio;
    assert!(a.available);
    assert_eq!(a.driver, "manual");
    assert_eq!(a.outputs, ["Manual Test Device", "Manual Second Device"]);
    assert_eq!(a.rates, [44100, 48000, 96000]);
    assert_eq!(a.buffers, [128, 256, 512, 1024]);
    assert!(
        a.info
            .starts_with("Running on \"Manual Test Device\" at 48000 Hz"),
        "{}",
        a.info
    );
}

#[test]
fn no_device_means_an_honest_message_not_a_made_up_device() {
    let mut sh = StudioShell::headless(1480, 900).unwrap();
    let audio = ManualBackend {
        devices: vec![],
        ..Default::default()
    };
    sh.install_devices(DeviceHost::with_backends(
        Box::new(audio),
        Box::new(Scripted::new()),
        None,
    ));
    let a = &sh.app.studio.settings.audio;
    assert!(a.outputs.is_empty());
    assert_eq!(
        a.info,
        "No audio device is running: no audio output device was found"
    );
    assert!(sh.devices().unwrap().running().is_none());
    let m = &sh.app.studio.settings.midi;
    assert!(m.inputs.is_empty() && m.info().starts_with("No MIDI input device was found."));
}

#[test]
fn choosing_an_output_reopens_the_real_stream_and_is_saved() {
    let mut r = rig("choose");
    assert_eq!(r.running().unwrap().0, None);
    r.request(R::SetOutput(Some(1)));
    assert_eq!(r.running().unwrap().0.as_deref(), Some("manual:1"));
    assert!(r
        .sh
        .app
        .studio
        .settings
        .audio
        .info
        .contains("Manual Second Device"));
    let saved = std::fs::read_to_string(r.dir.join("audio-device.json")).unwrap();
    assert!(saved.contains("manual:1"), "{saved}");
    // a restart finds the choice again
    let mut sh2 = StudioShell::headless(1480, 900).unwrap();
    sh2.install_devices(DeviceHost::with_backends(
        Box::new(r.audio.clone()),
        Box::new(r.midi.clone()),
        Some(r.dir.clone()),
    ));
    assert_eq!(
        sh2.devices()
            .unwrap()
            .running()
            .unwrap()
            .setup
            .device
            .as_deref(),
        Some("manual:1")
    );
}

#[test]
fn rate_and_buffer_apply_and_unsupported_values_are_refused() {
    let mut r = rig("rate");
    r.request(R::SetRate(96000));
    r.request(R::SetBuffer(256));
    assert_eq!(r.running().unwrap(), (None, 96000, 256));
    let before = r.running();
    r.request(R::SetRate(12345));
    assert_eq!(r.running(), before, "an unsupported rate changes nothing");
    assert!(r
        .sh
        .app
        .studio
        .settings
        .audio
        .info
        .contains("does not accept 12345 Hz"));
    r.request(R::SetBuffer(100));
    assert_eq!(r.running(), before);
}

#[test]
fn a_device_that_refuses_to_open_rolls_back_to_the_working_setup() {
    let mut r = rig("rollback");
    r.audio.1.lock().unwrap().push("manual:1".into());
    r.request(R::SetOutput(Some(1)));
    assert_eq!(
        r.running().unwrap().0,
        None,
        "the old stream is running again"
    );
    let info = &r.sh.app.studio.settings.audio.info;
    assert!(
        info.contains("Audio device:") && info.contains("refused to open"),
        "{info}"
    );
    assert!(
        !r.dir.join("audio-device.json").exists(),
        "a failed choice is never saved"
    );
    assert_eq!(r.host().audio.wanted.device, None);
    // the engine still works
    r.enable_keyboard();
    r.arm_midi_track(true);
    r.sh.pump_devices();
    assert!(r.sh.app.computer_key('z', true, false, false));
    r.sh.pump_devices();
    assert!(peak(&r.pull(2400)) > 0.001);
}

#[test]
fn a_damaged_or_unavailable_saved_device_falls_back_to_the_default_and_says_so() {
    let dir = tmp("saved");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("audio-device.json"),
        r#"{"version":1,"output":"gone:7","sampleRate":96000,"bufferSize":64}"#,
    )
    .unwrap();
    let mut sh = StudioShell::headless(1480, 900).unwrap();
    sh.install_devices(DeviceHost::with_backends(
        Box::new(ManualBackend::default()),
        Box::new(Scripted::new()),
        Some(dir.clone()),
    ));
    let h = sh.devices().unwrap();
    let run = h.running().expect("a stream runs on the default device");
    assert_eq!(run.setup.device, None);
    assert!(run.setup.note.as_deref().unwrap().contains("not available"));
    assert_eq!(
        h.audio.wanted.device.as_deref(),
        Some("gone:7"),
        "the saved choice is kept until the user picks another"
    );
    // garbage file: defaults, no crash
    std::fs::write(dir.join("audio-device.json"), "{ not json").unwrap();
    let mut sh = StudioShell::headless(1480, 900).unwrap();
    sh.install_devices(DeviceHost::with_backends(
        Box::new(ManualBackend::default()),
        Box::new(Scripted::new()),
        Some(dir),
    ));
    assert!(sh.devices().unwrap().running().is_some());
}

#[test]
fn unplugging_the_running_device_moves_to_the_default_and_replugging_returns() {
    let mut r = rig("hotplug");
    r.request(R::SetOutput(Some(1)));
    assert_eq!(r.running().unwrap().0.as_deref(), Some("manual:1"));
    let gone = r.audio.0.lock().unwrap().devices.remove(1);
    r.sh.pump_devices();
    assert_eq!(
        r.running().unwrap().0,
        None,
        "default device while the choice is gone"
    );
    assert!(r.sh.app.studio.settings.audio.outputs[1].contains("(not connected)"));
    assert!(r
        .sh
        .app
        .studio
        .settings
        .audio
        .info
        .contains("is not available"));
    r.audio.0.lock().unwrap().devices.push(gone);
    r.sh.pump_devices();
    assert_eq!(
        r.running().unwrap().0.as_deref(),
        Some("manual:1"),
        "the saved choice returns"
    );
    assert_eq!(
        r.sh.app.studio.settings.audio.outputs.len(),
        2,
        "no duplicate entry"
    );
}

/// Phase G: a driver error raised while the stream is running (a device unplugged mid-playback) is reported, the stream is
/// reopened on a device that exists, the error is consumed (no reopen loop), and the project is untouched.
#[test]
fn a_driver_error_mid_stream_reopens_the_stream_once_and_keeps_the_project() {
    let mut r = rig("midstream");
    r.sh.pump_devices();
    let before = r.running().expect("a stream is running");
    let opened = |r: &Rig| {
        r.audio
            .0
            .lock()
            .unwrap()
            .last
            .lock()
            .unwrap()
            .as_ref()
            .map(|a| Arc::as_ptr(a) as usize)
    };
    let first = opened(&r).expect("the stream was opened");
    *r.audio.0.lock().unwrap().stream_error.lock().unwrap() = Some(
        yamaar_audio_io::AudioError::StreamFailed("device unplugged".into()),
    );
    r.sh.pump_devices();
    let second = opened(&r).expect("the stream was opened again");
    assert_ne!(first, second, "the dead stream was replaced by a new one");
    assert_eq!(r.running(), Some(before), "running again on the same setup");
    assert!(
        r.host().status.contains("Audio device error") && r.host().status.contains("unplugged"),
        "the user is told: {}",
        r.host().status
    );
    // the error was consumed: more frames do not keep reopening the stream
    r.sh.pump_devices();
    r.sh.pump_devices();
    assert_eq!(opened(&r), Some(second), "no reopen loop");
    assert!(
        r.pull(512).iter().any(|x| x.abs() >= 0.0),
        "the new stream can be pulled"
    );
}

#[test]
fn a_stream_that_could_not_start_is_retried_when_a_device_appears() {
    let dir = tmp("late");
    let audio = Hot(
        Arc::new(Mutex::new(ManualBackend {
            devices: vec![],
            ..Default::default()
        })),
        Arc::default(),
    );
    let mut sh = StudioShell::headless(1480, 900).unwrap();
    sh.install_devices(DeviceHost::with_backends(
        Box::new(audio.clone()),
        Box::new(Scripted::new()),
        Some(dir),
    ));
    assert!(sh.devices().unwrap().running().is_none());
    let d = ManualBackend::default().devices[0].clone();
    audio.0.lock().unwrap().devices.push(d);
    sh.pump_devices();
    assert!(sh.devices().unwrap().running().is_some());
}

// ---- MIDI devices ----

#[test]
fn the_midi_page_shows_real_inputs_and_toggles_persist() {
    let mut r = rig("midi");
    let m = &r.sh.app.studio.settings.midi;
    assert_eq!(m.inputs.len(), 1);
    assert_eq!(m.inputs[0].label, "Keystation");
    assert!(m.inputs[0].enabled);
    assert!(r.midi.is_open("k"));
    r.request(R::SetMidiInput {
        index: 0,
        on: false,
    });
    assert!(!r.midi.is_open("k"));
    assert!(!r.sh.app.studio.settings.midi.inputs[0].enabled);
    assert!(std::fs::read_to_string(r.dir.join("midi-devices.json"))
        .unwrap()
        .contains("\"k\""));
    // restart: stays off
    let mut sh2 = StudioShell::headless(1480, 900).unwrap();
    let midi2 = Scripted::new();
    midi2.add_input("k", "Keystation");
    sh2.install_devices(DeviceHost::with_backends(
        Box::new(r.audio.clone()),
        Box::new(midi2.clone()),
        Some(r.dir.clone()),
    ));
    assert!(!midi2.is_open("k"));
    r.request(R::SetMidiInput { index: 0, on: true });
    assert!(r.midi.is_open("k") && !r.dir.join("midi-devices.json").exists());
}

#[test]
fn midi_removal_and_return_are_shown_and_handled() {
    let mut r = rig("midiplug");
    let p = r.midi.remove_input("k").unwrap();
    r.request(R::RefreshMidi);
    let row = r.sh.app.studio.settings.midi.inputs[0].clone();
    assert!(row.label.ends_with("(not connected)") && !row.selectable);
    // an absent device cannot be switched on
    r.request(R::SetMidiInput { index: 0, on: true });
    assert!(!r.midi.is_open("k"));
    r.midi.readd_input(p);
    r.request(R::RefreshMidi);
    assert!(r.midi.is_open("k"));
    assert_eq!(r.sh.app.studio.settings.midi.inputs.len(), 1);
}

#[test]
fn a_midi_note_sounds_only_with_an_armed_midi_track_and_ends_on_note_off() {
    let mut r = rig("midinote");
    r.sh.pump_devices();
    // disarmed: refused, silent
    assert!(r.midi.inject("k", &[0x90, 60, 100]));
    assert!(peak(&r.pull(4800)) < 1e-6, "no armed track: no sound");
    r.midi.inject("k", &[0x80, 60, 0]);
    r.arm_midi_track(true);
    r.sh.pump_devices();
    r.midi.inject("k", &[0x90, 60, 100]);
    assert!(peak(&r.pull(4800)) > 0.001, "armed: the note sounds");
    r.midi.inject("k", &[0x80, 60, 0]);
    r.pull(9600);
    assert!(peak(&r.pull(2400)) < 1e-4, "note-off: the note has ended");
}

#[test]
fn unplugging_a_midi_keyboard_with_a_held_key_does_not_leave_a_stuck_note() {
    let mut r = rig("stuck");
    r.arm_midi_track(true);
    r.sh.pump_devices();
    r.midi.inject("k", &[0x90, 64, 90]);
    assert!(peak(&r.pull(4800)) > 0.001);
    r.midi.remove_input("k");
    r.request(R::RefreshMidi);
    r.pull(9600);
    assert!(
        peak(&r.pull(2400)) < 1e-4,
        "the removed device's note was released"
    );
}

// ---- Computer MIDI keyboard ----

#[test]
fn the_computer_keyboard_plays_the_armed_track_through_the_real_stream() {
    let mut r = rig("kb");
    r.enable_keyboard();
    r.sh.pump_devices();
    // keyboard on, nothing armed: refused with the original's text
    assert!(r.sh.app.computer_key('z', true, false, false));
    assert!(r
        .sh
        .app
        .studio
        .settings
        .keyboard
        .status()
        .starts_with("On, but nothing to play"));
    assert!(r.sh.app.take_live_notes().is_empty());
    r.arm_midi_track(true);
    r.sh.pump_devices();
    assert!(r
        .sh
        .app
        .studio
        .settings
        .keyboard
        .status()
        .contains("armed MIDI track"));
    assert!(r.sh.app.computer_key('z', true, false, false));
    r.sh.pump_devices();
    assert!(peak(&r.pull(4800)) > 0.001);
    r.sh.app.computer_key('z', false, false, false);
    r.sh.pump_devices();
    r.pull(9600);
    assert!(peak(&r.pull(2400)) < 1e-4);
}

#[test]
fn computer_keyboard_notes_carry_the_right_pitch_and_velocity_and_repeats_are_one_note() {
    let mut sh = StudioShell::headless(1480, 900).unwrap();
    sh.app.live_notes_ready = true;
    sh.app
        .studio
        .tracks
        .iter_mut()
        .find(|t| t.kind == yamaar_ui::arrangement::RowKind::Midi)
        .unwrap()
        .header
        .armed = true;
    sh.app
        .studio
        .settings
        .keyboard
        .set_enabled(true, &mut |_, _, _| true);
    let (low, vel) = (
        sh.app.studio.settings.keyboard.lowest_pitch() as u8,
        sh.app.studio.settings.keyboard.velocity() as u8,
    );
    sh.app.computer_key('z', true, false, false);
    sh.app.computer_key('z', true, false, false); // auto-repeat
    sh.app.computer_key('s', true, false, false); // the first black key
    sh.app.computer_key('z', false, false, false);
    sh.app.computer_key('s', false, false, false);
    use yamaar_ui::app::LiveNote as N;
    assert_eq!(
        sh.app.take_live_notes(),
        [
            N {
                pitch: low,
                velocity: vel,
                on: true
            },
            N {
                pitch: low + 1,
                velocity: vel,
                on: true
            },
            N {
                pitch: low,
                velocity: 0,
                on: false
            },
            N {
                pitch: low + 1,
                velocity: 0,
                on: false
            },
        ]
    );
}

#[test]
fn focus_loss_disable_and_disarm_release_every_held_computer_key() {
    use yamaar_ui::app::LiveNote as N;
    let mut sh = StudioShell::headless(1480, 900).unwrap();
    sh.app.live_notes_ready = true;
    let arm = |sh: &mut StudioShell, on| {
        sh.app
            .studio
            .tracks
            .iter_mut()
            .find(|t| t.kind == yamaar_ui::arrangement::RowKind::Midi)
            .unwrap()
            .header
            .armed = on
    };
    arm(&mut sh, true);
    sh.app
        .studio
        .settings
        .keyboard
        .set_enabled(true, &mut |_, _, _| true);
    sh.app.sync_keyboard_target();
    let offs = |n: Vec<N>| n.iter().filter(|x| !x.on).count();
    // focus loss
    sh.app.computer_key('z', true, false, false);
    sh.app.computer_key('x', true, false, false);
    sh.app.take_live_notes();
    sh.app.focus_lost();
    assert_eq!(offs(sh.app.take_live_notes()), 2);
    assert!(sh.app.studio.settings.keyboard.held_pitches().is_empty());
    // disarm while a key is down
    sh.app.computer_key('z', true, false, false);
    sh.app.take_live_notes();
    arm(&mut sh, false);
    sh.app.sync_keyboard_target();
    assert_eq!(
        offs(sh.app.take_live_notes()),
        1,
        "the track was disarmed: its note is released"
    );
    // the key coming up later does not send a second note-off
    sh.app.computer_key('z', false, false, false);
    assert!(sh.app.take_live_notes().is_empty());
    // the stream went away
    arm(&mut sh, true);
    sh.app.sync_keyboard_target();
    sh.app.computer_key('z', true, false, false);
    sh.app.take_live_notes();
    sh.app.live_notes_ready = false;
    sh.app.sync_keyboard_target();
    assert_eq!(offs(sh.app.take_live_notes()), 1);
}

#[test]
fn switching_the_device_with_a_note_held_ends_the_note() {
    let mut r = rig("switchheld");
    r.enable_keyboard();
    r.arm_midi_track(true);
    r.sh.pump_devices();
    r.sh.app.computer_key('z', true, false, false);
    r.sh.pump_devices();
    assert!(peak(&r.pull(4800)) > 0.001);
    r.request(R::SetOutput(Some(1)));
    // the new stream is a new engine: it starts silent although the key is still down
    assert!(peak(&r.pull(4800)) < 1e-6);
    r.sh.app.computer_key('z', false, false, false);
    r.sh.pump_devices();
    assert!(peak(&r.pull(4800)) < 1e-6, "the late note-off does no harm");
}

// ---- Studio mode with a project ----

#[test]
fn a_project_stream_uses_the_chosen_device_and_keeps_live_notes_working() {
    let mut r = rig("project");
    let path = r.dir.join("song.json");
    std::fs::create_dir_all(&r.dir).unwrap();
    let p = yamaar_app::project_view::sample_project();
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    r.sh.load_project(path.to_str().unwrap(), true).unwrap();
    assert!(r.host().running().is_some());
    r.request(R::SetRate(44100));
    assert_eq!(r.running().unwrap().1, 44100);
    r.request(R::SetOutput(Some(1)));
    assert_eq!(r.running().unwrap(), (Some("manual:1".into()), 44100, 512));
    assert!(
        r.sh.app.external_clock,
        "the project engine still drives the playhead"
    );
}

// ---- the pages themselves: clicks reach the real devices ----

mod pages {
    use super::*;
    use yamaar_gfx::Rect;
    use yamaar_ui::settings::layout::{compute, Ctl};

    fn side() -> Rect {
        Rect::new(0.0, 52.0, 320.0, yamaar_ui::studio::vh() - 52.0 - 24.0)
    }
    fn centre(r: Rect) -> (f32, f32) {
        (r.x + r.w * 0.5, r.y + r.h * 0.5)
    }
    fn click(sh: &mut StudioShell, p: (f32, f32)) {
        sh.app.mouse_down(p.0, p.1);
        sh.app.mouse_up_at(Some(p));
        sh.pump_settings();
    }
    fn click_ctl(sh: &mut StudioShell, c: Ctl) {
        let r = compute(side(), &sh.app.studio.settings)
            .control_rect(c)
            .unwrap_or_else(|| panic!("no control {c:?}"));
        click(sh, centre(r));
    }
    fn pick(sh: &mut StudioShell, text: &str) {
        let e = sh
            .app
            .menu_entries()
            .into_iter()
            .find(|e| e.0 == text)
            .unwrap_or_else(|| panic!("no menu entry {text}"));
        click(sh, centre(e.2));
    }
    fn open_page(sh: &mut StudioShell, kind: i32) {
        click(sh, (22.0, 52.0 + 6.0 + 6.0 * 38.0 + 17.0));
        sh.app.show_settings_section(kind);
    }

    #[test]
    fn the_output_combo_lists_real_devices_and_picking_one_switches_the_stream() {
        let mut r = rig("page-out");
        open_page(&mut r.sh, 0);
        click_ctl(&mut r.sh, Ctl::AudioOutput);
        let names: Vec<String> = r.sh.app.menu_entries().into_iter().map(|e| e.0).collect();
        assert_eq!(
            names,
            [
                "Default Output",
                "Manual Test Device",
                "Manual Second Device"
            ]
        );
        pick(&mut r.sh, "Manual Second Device");
        assert_eq!(r.running().unwrap().0.as_deref(), Some("manual:1"));
        r.sh.render();
        // and back to whatever the system's default is
        click_ctl(&mut r.sh, Ctl::AudioOutput);
        pick(&mut r.sh, "Default Output");
        assert_eq!(r.running().unwrap().0, None);
        assert_eq!(
            r.sh.app.studio.settings.audio.output_name(),
            "Default Output"
        );
    }

    #[test]
    fn the_refresh_button_shows_a_new_device_at_once() {
        let mut r = rig("page-refresh");
        open_page(&mut r.sh, 0);
        let mut d = ManualBackend::default().devices[1].clone();
        d.id = "manual:2".into();
        d.name = "Third".into();
        r.audio.0.lock().unwrap().devices.push(d);
        click_ctl(&mut r.sh, Ctl::AudioRefresh);
        assert_eq!(r.sh.app.studio.settings.audio.outputs[2], "Third");
        assert_eq!(r.running().unwrap().0, None, "the stream was left alone");
    }

    #[test]
    fn a_device_that_is_gone_is_shown_but_cannot_be_picked() {
        let mut r = rig("page-gone");
        r.request(R::SetOutput(Some(1)));
        r.audio.0.lock().unwrap().devices.remove(1);
        r.sh.pump_devices();
        assert!(
            r.sh.app
                .studio
                .status_message
                .contains("\"Manual Second Device\" is not available"),
            "said outside the page too: {}",
            r.sh.app.studio.status_message
        );
        open_page(&mut r.sh, 0);
        click_ctl(&mut r.sh, Ctl::AudioOutput);
        let e = r.sh.app.menu_entries();
        assert_eq!(e[2].0, "Manual Second Device  (not connected)");
        assert!(!e[2].1 && e[0].1 && e[1].1);
    }

    #[test]
    fn rate_and_buffer_combos_offer_only_what_the_device_accepts() {
        let mut r = rig("page-rate");
        open_page(&mut r.sh, 0);
        click_ctl(&mut r.sh, Ctl::AudioRate);
        let rates: Vec<String> = r.sh.app.menu_entries().into_iter().map(|e| e.0).collect();
        assert_eq!(rates, ["44100 Hz", "48000 Hz", "96000 Hz"]);
        pick(&mut r.sh, "96000 Hz");
        click_ctl(&mut r.sh, Ctl::AudioBuffer);
        let b: Vec<String> = r.sh.app.menu_entries().into_iter().map(|e| e.0).collect();
        assert_eq!(
            b,
            ["128 samples", "256 samples", "512 samples", "1024 samples"]
        );
        pick(&mut r.sh, "128 samples");
        assert_eq!(r.running().unwrap(), (None, 96000, 128));
    }

    #[test]
    fn without_an_input_device_the_box_offers_only_no_input() {
        let mut r = rig("page-in");
        open_page(&mut r.sh, 0);
        click_ctl(&mut r.sh, Ctl::AudioInput);
        let names: Vec<String> = r.sh.app.menu_entries().into_iter().map(|e| e.0).collect();
        assert_eq!(names, ["No Input"]);
        pick(&mut r.sh, "No Input");
        assert!(r.running().is_some(), "playback is not affected");
    }

    #[test]
    fn the_midi_page_toggles_and_refreshes_real_inputs() {
        let mut r = rig("page-midi");
        open_page(&mut r.sh, 1);
        click_ctl(&mut r.sh, Ctl::MidiInput(0));
        assert!(!r.midi.is_open("k"));
        click_ctl(&mut r.sh, Ctl::MidiInput(0));
        assert!(r.midi.is_open("k"));
        r.midi.add_input("p", "Pad Controller");
        click_ctl(&mut r.sh, Ctl::MidiRefresh);
        assert_eq!(r.sh.app.studio.settings.midi.inputs.len(), 2);
        assert!(r.midi.is_open("p"));
        r.sh.render();
    }

    #[test]
    fn the_midi_page_options_are_real_clicks_that_reach_the_host_and_are_saved() {
        let mut r = rig("page-midi-opts");
        open_page(&mut r.sh, 1);
        click_ctl(&mut r.sh, Ctl::MidiClock);
        click_ctl(&mut r.sh, Ctl::MidiThru);
        click_ctl(&mut r.sh, Ctl::MidiChannel);
        let names: Vec<String> = r.sh.app.menu_entries().into_iter().map(|e| e.0).collect();
        assert_eq!(names.len(), 17);
        assert_eq!(
            (names[0].as_str(), names[16].as_str()),
            ("All channels", "Channel 16")
        );
        pick(&mut r.sh, "Channel 5");
        let v = &r.sh.app.studio.settings.midi;
        assert_eq!((v.channel, v.send_clock, v.thru), (5, true, true));
        assert!(r.dir.join("midi-options.json").exists());
        // and a click on a switch turns it off again
        click_ctl(&mut r.sh, Ctl::MidiThru);
        assert!(!r.sh.app.studio.settings.midi.thru);
        r.sh.render();
    }

    #[test]
    fn without_a_device_layer_the_pages_keep_the_original_unavailable_text() {
        let mut sh = StudioShell::headless(1480, 900).unwrap();
        open_page(&mut sh, 0);
        assert!(compute(side(), &sh.app.studio.settings)
            .control_rect(Ctl::AudioOutput)
            .is_none());
        assert!(!sh.app.studio.settings.audio.available && !sh.app.studio.settings.midi.available);
    }
}

// ---- the operating system's own back-end (this machine) ----

/// Uses ALSA for real: opens a real ALSA stream on ALSA's `null` device, chosen by its id (as `YAMAAR_AUDIO_DEVICE` does). `null`
/// is no device, so the box does not offer it; it is shown only while it is the chosen one. This proves the choice reaches the
/// OS back-end on a machine without sound hardware; it is NOT a sound-card test. Skipped (with a printed reason) where ALSA is
/// missing, e.g. on Windows and macOS runners.
#[test]
fn choosing_alsas_null_device_by_id_opens_a_real_os_stream() {
    let dir = tmp("realalsa");
    let mut sh = StudioShell::headless(1480, 900).unwrap();
    let mut host = DeviceHost::real(Some(dir.clone()));
    if !host.audio.outputs().iter().any(|e| e.id == "null") {
        eprintln!(
            "skipped: no ALSA null device here (back-end: {})",
            host.audio.backend_name()
        );
        return;
    }
    let rows = |h: &DeviceHost| h.audio.rows(yamaar_audio_io::Direction::Output);
    assert!(
        rows(&host).iter().all(|r| r.id.as_deref() != Some("null")),
        "not a device, so not offered"
    );
    host.audio.wanted.device = Some("null".into());
    host.audio.refresh();
    let i = rows(&host)
        .iter()
        .position(|r| r.id.as_deref() == Some("null"))
        .expect("shown while it is chosen");
    sh.install_devices(host);
    sh.app.studio.settings.requests.push(R::SetOutput(Some(i)));
    sh.pump_settings();
    let run = sh
        .devices()
        .unwrap()
        .running()
        .expect("the null device opens")
        .clone();
    assert_eq!(run.setup.device.as_deref(), Some("null"));
    assert!(
        sh.app.studio.settings.audio.info.starts_with("Running on"),
        "{}",
        sh.app.studio.settings.audio.info
    );
    assert!(std::fs::read_to_string(dir.join("audio-device.json"))
        .unwrap()
        .contains("null"));
}

/// Device loss and recovery (no project open: the stream is the device host's own): the driver fails five times in a row, and
/// then the device itself disappears while the stream is running. Every failure is reported, none of them panics or leaves a
/// reopen storm, and the stream comes back by itself when the device is plugged in again.
#[test]
fn repeated_driver_errors_and_a_vanished_device_are_survived_and_the_stream_returns() {
    let mut r = rig("repeatloss");
    r.sh.pump_devices();
    let before = r.running().expect("a stream is running");
    for i in 0..5 {
        *r.audio.0.lock().unwrap().stream_error.lock().unwrap() = Some(
            yamaar_audio_io::AudioError::StreamFailed(format!("glitch {i}")),
        );
        r.sh.pump_devices();
        assert_eq!(
            r.running(),
            Some(before.clone()),
            "running again after error {i}"
        );
        assert!(
            r.host().status.contains(&format!("glitch {i}")),
            "i={i} status={:?} running={:?}",
            r.host().status,
            r.running()
        );
    }
    // the device vanishes while the stream is running
    let gone = std::mem::take(&mut r.audio.0.lock().unwrap().devices);
    assert!(!gone.is_empty());
    *r.audio.0.lock().unwrap().stream_error.lock().unwrap() = Some(
        yamaar_audio_io::AudioError::StreamFailed("device removed".into()),
    );
    r.sh.pump_devices();
    r.sh.pump_devices();
    assert!(r.running().is_none(), "no device, no stream, and no panic");
    assert!(
        r.host().status.contains("device removed") || r.host().status.contains("Audio"),
        "the user is told: {}",
        r.host().status
    );
    // plugged in again: the stream returns without the user doing anything
    r.audio.0.lock().unwrap().devices = gone;
    r.sh.pump_devices();
    assert!(r.running().is_some(), "the stream came back");
}

/// Device loss WITH a project open (Campaign 7). The project engine owns the stream here, and it learns of a dead stream in the
/// frame (`pump`), not in the device host's idle poll. SIMULATED with the manual test backend (the injected failure is what a
/// driver error looks like to the engine); no real hardware was unplugged.
/// While playing, with a key held and an edit in the history: the stream fails, then the device vanishes, then returns. The project
/// and its undo history are untouched at every step, editing still works with no stream, the held key leaves no stuck note on the
/// new stream, nothing of the dead stream is heard once stopped, and the stream returns by itself.
#[test]
fn device_loss_with_a_project_open_while_playing_keeps_the_project_and_recovers() {
    let mut r = rig("projloss");
    let path = r.dir.join("song.json");
    std::fs::create_dir_all(&r.dir).unwrap();
    let p = yamaar_app::project_view::sample_project();
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    r.sh.load_project(path.to_str().unwrap(), true).unwrap();
    r.frame();
    r.enable_keyboard();
    r.arm_midi_track(true);
    // one recorded edit, so there is history to protect
    r.sh.app
        .apply_command(yamaar_edit::manager::ProjectCommand::SetMetronome { on: true })
        .unwrap();
    let (project_before, depth_before) = {
        let m = r.sh.app.manager.as_ref().unwrap();
        (m.project().clone(), m.depth())
    };
    r.frame();
    // playing, with a key held down
    assert!(r.sh.app.key(yamaar_ui::app::AppKey::Space));
    r.frame();
    assert!(r.sh.app.studio.header.playing, "playing");
    r.sh.app.computer_key('z', true, false, false);
    r.frame();
    let stream = |r: &Rig| {
        r.audio
            .0
            .lock()
            .unwrap()
            .last
            .lock()
            .unwrap()
            .as_ref()
            .map(|a| Arc::as_ptr(a) as usize)
    };
    let first = stream(&r).expect("the project stream is open");
    *r.audio.0.lock().unwrap().stream_error.lock().unwrap() = Some(
        yamaar_audio_io::AudioError::StreamFailed("project device unplugged".into()),
    );
    r.frame();
    r.frame();
    let second = stream(&r).expect("reopened");
    assert_ne!(first, second, "the dead stream was replaced");
    assert!(
        r.host().status.contains("project device unplugged"),
        "the user is told: {}",
        r.host().status
    );
    let unchanged = |r: &Rig, what: &str| {
        let m = r.sh.app.manager.as_ref().unwrap();
        assert_eq!(
            m.project(),
            &project_before,
            "{what}: the project is untouched"
        );
        assert_eq!(m.depth(), depth_before, "{what}: so is its history");
    };
    unchanged(&r, "after the first failure");
    // the new stream is a new engine: it is stopped, and the transport shows that instead of a "playing" with nobody playing
    assert!(
        !r.sh.app.studio.header.playing,
        "the transport shows the stopped new engine"
    );
    // the key is released after the failure: the new stream makes no sound of the old one
    r.sh.app.computer_key('z', false, false, false);
    r.frame();
    r.pull(9600);
    assert!(
        peak(&r.pull(2400)) < 1e-4,
        "the new stream is silent: no stuck note, no stale audio"
    );
    // the device vanishes while the project is open
    r.sh.set_stream_retry(Duration::ZERO);
    let gone = std::mem::take(&mut r.audio.0.lock().unwrap().devices);
    *r.audio.0.lock().unwrap().stream_error.lock().unwrap() = Some(
        yamaar_audio_io::AudioError::StreamFailed("device removed".into()),
    );
    r.frame();
    r.frame();
    assert!(r.running().is_none(), "no device, no stream, no panic");
    unchanged(&r, "with no device");
    // editing still works while there is no stream, and is undone exactly
    r.sh.app
        .apply_command(yamaar_edit::manager::ProjectCommand::SetCountIn { bars: 2 })
        .unwrap();
    assert!(r.sh.app.undo());
    unchanged(&r, "an edit made with no device and undone");
    // the device returns: the stream comes back by itself and the project is still the same
    r.audio.0.lock().unwrap().devices = gone;
    r.sh.pump_devices(); // the periodic device refresh finds it
    r.frame();
    eprintln!(
        "PROBE running={:?} status={:?} ext={}",
        r.running(),
        r.host().status,
        r.sh.app.external_clock
    );
    assert!(r.running().is_some(), "the stream came back");
    assert!(
        r.sh.app.external_clock,
        "the project engine drives the playhead again"
    );
    unchanged(&r, "after the device returned");
}

/// A device that stays LISTED but refuses to open (busy, asleep) after a driver error is retried on a timer, without the device
/// list changing, and it is the PROJECT's engine that comes back (before this was fixed only the notes-only stream returned, and
/// only when the list changed). SIMULATED with the manual test backend.
#[test]
fn a_listed_device_that_refuses_to_open_is_retried_and_the_project_engine_returns() {
    let mut r = rig("refuses");
    let path = r.dir.join("song.json");
    std::fs::create_dir_all(&r.dir).unwrap();
    let p = yamaar_app::project_view::sample_project();
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    r.sh.load_project(path.to_str().unwrap(), true).unwrap();
    r.frame();
    assert!(r.sh.app.external_clock, "the project engine runs");
    r.sh.set_stream_retry(Duration::ZERO);
    // it refuses to open, though it is still listed
    r.audio.0.lock().unwrap().fail_open = Some(yamaar_audio_io::AudioError::DeviceNotFound(
        "manual:0 is busy".into(),
    ));
    *r.audio.0.lock().unwrap().stream_error.lock().unwrap() = Some(
        yamaar_audio_io::AudioError::StreamFailed("device busy".into()),
    );
    r.frame();
    r.frame();
    assert!(r.running().is_none(), "the device refuses");
    assert!(
        r.host().status.contains("could not be reopened"),
        "the user is told: {}",
        r.host().status
    );
    assert!(
        !r.sh.app.external_clock,
        "no engine while there is no stream"
    );
    // it stops refusing; no list change, no user action
    r.audio.0.lock().unwrap().fail_open = None;
    r.frame();
    r.frame();
    assert!(r.running().is_some(), "the stream came back by itself");
    assert!(
        r.sh.app.external_clock,
        "and it is the project's engine, not only the notes-only stream"
    );
}
