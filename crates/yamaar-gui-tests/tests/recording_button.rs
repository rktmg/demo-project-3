//! The Record button through the real shell (checkpoint 08ba): arm a track, press Record, let audio flow, press it
//! again, and the take is a clip in the project and a WAV on disk.
//!
//! AUTOMATED tests only. Back-end = `ManualBackend` + a scripted capture source (TEST DOUBLES): they prove the wiring
//! (button -> recorder -> files -> clips) and say NOTHING about real sound cards or microphones.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::device_host::DeviceHost;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_midi_io::scripted::Scripted;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::settings::SettingsRequest as R;

mod support;
use support::mic::Mic;

const RECORD_BUTTON: (f32, f32) = (518.0 + 17.0, 9.0 + 17.0);

struct Rig {
    sh: StudioShell,
    manual: ManualBackend,
    dir: PathBuf,
}

fn rig(name: &str, armed: bool, input_channel: i64) -> Rig {
    rig_with_inputs(name, armed, input_channel, &["", ""])
}

/// A rig whose capture device offers `names.len()` channels called `names` ("" = no name).
fn rig_with_inputs(name: &str, armed: bool, input_channel: i64, names: &[&str]) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-recbtn-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let manual = ManualBackend {
        input_names: names.iter().map(|n| n.to_string()).collect(),
        ..ManualBackend::default()
    };
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.install_devices(DeviceHost::with_backends(
        Box::new(Mic(manual.clone(), 11)),
        Box::new(Scripted::new()),
        Some(dir.join("cfg")),
    ));
    sh.app.studio.settings.requests.push(R::SetInput(Some(0)));
    sh.pump_settings();
    let mut p = Project::new("rec", "Rec");
    let mut vox = Track::new(1, "Vox", TrackKind::Audio);
    vox.armed = armed;
    vox.input_channel = input_channel;
    p.tracks = vec![vox, Track::new(2, "Master", TrackKind::Master)];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    Rig { sh, manual, dir }
}

impl Rig {
    /// Lets the output stream run (the engine only consumes commands and moves the transport when it is pulled).
    fn pull(&self, frames: usize) {
        let cb = self.manual.last.lock().unwrap().clone().expect("a stream");
        let mut out = vec![0.0f32; 512];
        for _ in 0..frames / 256 {
            cb.lock().unwrap().process(&mut out, 2);
        }
    }
    fn press_record(&mut self) {
        self.sh.app.mouse_down(RECORD_BUTTON.0, RECORD_BUTTON.1);
        self.sh.app.mouse_up_at(Some(RECORD_BUTTON));
        self.sh.pump(Some(Duration::ZERO));
    }
    /// Runs the shell and the output stream in real time (48 kHz) until `done`.
    fn run_until(&mut self, what: &str, mut done: impl FnMut(&mut StudioShell) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        let mut last = Instant::now();
        let mut owed = 0.0f64;
        while !done(&mut self.sh) {
            assert!(Instant::now() < end, "timed out: {what}");
            owed += last.elapsed().as_secs_f64() * 48000.0;
            last = Instant::now();
            let blocks = (owed / 256.0) as usize;
            owed -= (blocks * 256) as f64;
            self.pull(blocks * 256);
            self.sh.pump(Some(Duration::ZERO));
            std::thread::sleep(Duration::from_millis(3));
        }
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn recording_an_armed_track_makes_a_clip_and_a_wav_file() {
    let mut r = rig("ok", true, 0);
    r.press_record();
    assert!(r.sh.is_recording(), "{}", r.sh.app.studio.status_message);
    assert!(r.sh.app.studio.header.recording);
    r.run_until("a second of audio has been played", |sh| {
        sh.app.studio.view.playhead_beats > 2.0
    });
    r.press_record(); // off
    assert!(!r.sh.app.studio.header.recording);
    r.run_until("the files are written", |sh| !sh.is_recording());
    let text = r.sh.app.studio.status_message.clone();
    assert!(text.starts_with("Recorded "), "{text}");
    // one pass normally; a very slow machine may see the two clocks drift apart and split it (never hundreds of takes)
    let p = r.sh.project().unwrap();
    assert!((1..=3).contains(&p.clips.len()), "{text}");
    let asset = &p.assets[0];
    assert!(asset.path.contains("Vox Take 1.wav"), "{}", asset.path);
    assert!(asset.path.contains("Recordings"), "{}", asset.path);
    let wav = yamaar_media::wav::read(&std::fs::read(&asset.path).unwrap()).unwrap();
    assert_eq!(wav.channels.len(), 1);
    assert!(wav.channels[0].len() > 1000);
    // the scripted device delivers frame k of channel 0 as k / 100000, so the file is a rising ramp
    assert!(wav.channels[0].windows(2).all(|w| w[1] >= w[0]));
    assert!(!r.sh.app.studio.clips.is_empty(), "the clip is on screen");
    if let Ok(dir) = std::env::var("YAMAAR_SHOTS") {
        r.sh.render();
        r.sh.save_png(&format!("{dir}/recorded-take.png")).unwrap();
    }
}

#[test]
fn nothing_armed_says_so_and_the_button_goes_off() {
    let mut r = rig("unarmed", false, 0);
    r.press_record();
    assert!(!r.sh.is_recording());
    assert!(!r.sh.app.studio.header.recording);
    assert_eq!(
        r.sh.app.studio.status_message,
        "Arm an audio or MIDI track (R) to record."
    );
}

#[test]
fn an_input_the_device_does_not_have_is_said_and_nothing_starts() {
    let mut r = rig("badinput", true, 5);
    r.press_record();
    assert!(!r.sh.is_recording());
    assert_eq!(
        r.sh.app.studio.status_message,
        "\"Vox\" was not recorded: its input (6) is not available on this device."
    );
}

#[test]
fn without_a_chosen_input_the_message_points_to_settings() {
    let mut r = rig("noinput", true, 0);
    r.sh.app.studio.settings.requests.push(R::SetInput(None));
    r.sh.pump_settings();
    r.press_record();
    assert!(!r.sh.is_recording());
    assert_eq!(
        r.sh.app.studio.status_message,
        "No audio input is chosen (Settings > Audio)."
    );
}

/// Clicks the IN box of the first strip (the Vox track) and returns the menu entries.
fn open_in_menu(r: &mut Rig) -> Vec<(String, bool, bool, f32, f32)> {
    let (strips, _) = yamaar_ui::studio::mixer_strips(&r.sh.app.studio);
    let area_h = yamaar_ui::studio::vh() - 24.0 - yamaar_ui::studio::mixer_y();
    let g = yamaar_ui::mixer::strip_geometry(yamaar_ui::mixer::STRIP_W, area_h, &strips[0]);
    let b = g.input.expect("an IN box");
    let (x, y) = (
        325.0 + b.x + b.w / 2.0,
        yamaar_ui::studio::mixer_y() + b.y + b.h / 2.0,
    );
    r.sh.app.mouse_down(x, y);
    r.sh.app.mouse_up_at(Some((x, y)));
    r.sh.app.popup_entries()
}

fn choose(r: &mut Rig, text: &str) {
    let e = r.sh.app.popup_entries();
    let (_, _, _, x, y) = e
        .iter()
        .find(|e| e.0 == text)
        .unwrap_or_else(|| panic!("no entry {text}: {e:?}"))
        .clone();
    r.sh.app.mouse_down(x, y);
    r.sh.app.mouse_up_at(Some((x, y)));
    r.sh.pump(Some(Duration::ZERO));
}

#[test]
fn the_in_box_lists_the_device_inputs_and_the_choice_reaches_the_project() {
    let mut r = rig("inmenu", true, 0);
    let e = open_in_menu(&mut r);
    let texts: Vec<_> = e.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(
        texts,
        ["Input 1", "Input 2", "Inputs 1 + 2 (stereo)"],
        "{e:?}"
    );
    assert!(e[0].1, "Input 1 is ticked (the track records from it)");
    if let Ok(dir) = std::env::var("YAMAAR_SHOTS") {
        r.sh.render();
        r.sh.save_png(&format!("{dir}/mixer-in-menu.png")).unwrap();
    }
    choose(&mut r, "Inputs 1 + 2 (stereo)");
    let t = r.sh.project().unwrap().track(1).unwrap();
    assert_eq!((t.input_channel, t.input_stereo), (0, true));
    let (strips, _) = yamaar_ui::studio::mixer_strips(&r.sh.app.studio);
    assert_eq!(strips[0].in_text, "In 1+2");
    // and the next recording is stereo: two channels in the file
    r.press_record();
    assert!(r.sh.is_recording(), "{}", r.sh.app.studio.status_message);
    r.run_until("audio plays", |sh| sh.app.studio.view.playhead_beats > 1.0);
    r.press_record();
    r.run_until("written", |sh| !sh.is_recording());
    let p = r.sh.project().unwrap();
    let wav = yamaar_media::wav::read(&std::fs::read(&p.assets[0].path).unwrap()).unwrap();
    assert_eq!(wav.channels.len(), 2);
}

#[test]
fn mono_input_two_is_chosen_and_an_unavailable_saved_input_is_shown() {
    let mut r = rig("in2", true, 0);
    open_in_menu(&mut r);
    choose(&mut r, "Input 2");
    let t = r.sh.project().unwrap().track(1).unwrap();
    assert_eq!((t.input_channel, t.input_stereo), (1, false));
    let (strips, _) = yamaar_ui::studio::mixer_strips(&r.sh.app.studio);
    assert_eq!(strips[0].in_text, "In 2");
    // a project saved with input 6: the menu says it is not on this device
    let mut r = rig("in6", true, 5);
    let e = open_in_menu(&mut r);
    let last = e.last().unwrap();
    assert_eq!(last.0, "Input 6 (not on this device)");
    assert!(last.1 && !last.2, "ticked and disabled: {last:?}");
}

#[test]
fn without_an_open_input_the_box_says_no_device_and_offers_to_open_it() {
    let mut r = rig("noin", true, 0);
    r.sh.app.studio.settings.requests.push(R::SetInput(None));
    r.sh.pump_settings();
    r.sh.pump(Some(Duration::ZERO));
    let (strips, _) = yamaar_ui::studio::mixer_strips(&r.sh.app.studio);
    assert_eq!(strips[0].in_text, "No device");
    let e = open_in_menu(&mut r);
    assert_eq!(
        e.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(),
        ["Open audio input"]
    );
    choose(&mut r, "Open audio input");
    r.sh.pump(Some(Duration::ZERO));
    let (strips, _) = yamaar_ui::studio::mixer_strips(&r.sh.app.studio);
    assert_eq!(strips[0].in_text, "In 1");
}

// ---- the Rec. offset row of the Audio page ----

mod rec_offset {
    use super::*;
    use yamaar_gfx::Rect;
    use yamaar_ui::settings::draw::offset_parts;
    use yamaar_ui::settings::layout::{compute, Ctl};

    fn side() -> Rect {
        Rect::new(0.0, 52.0, 320.0, yamaar_ui::studio::vh() - 52.0 - 24.0)
    }

    /// Opens the Audio page and returns the centres of the `-` and `+` buttons.
    fn buttons(r: &mut Rig) -> ((f32, f32), (f32, f32)) {
        r.sh.app.mouse_down(22.0, 52.0 + 6.0 + 6.0 * 38.0 + 17.0);
        r.sh.app.mouse_up_at(None);
        r.sh.app.show_settings_section(0);
        let row = compute(side(), &r.sh.app.studio.settings)
            .control_rect(Ctl::AudioOffset)
            .expect("the Rec. offset row");
        let (_, dec, inc) = offset_parts(row);
        (
            (dec.x + dec.w / 2.0, dec.y + dec.h / 2.0),
            (inc.x + inc.w / 2.0, inc.y + inc.h / 2.0),
        )
    }

    fn click(r: &mut Rig, p: (f32, f32)) {
        r.sh.app.mouse_down(p.0, p.1);
        r.sh.app.mouse_up_at(Some(p));
        r.sh.pump_settings();
    }

    fn saved_offset(r: &Rig) -> Option<String> {
        let text = std::fs::read_to_string(r.dir.join("cfg").join("audio-device.json")).ok()?;
        text.split("\"recordOffset\":").nth(1).map(|t| {
            t.trim_start()
                .split([',', '}'])
                .next()
                .unwrap()
                .trim()
                .to_string()
        })
    }

    #[test]
    fn the_buttons_step_the_offset_and_it_is_saved() {
        let mut r = rig("offset", true, 0);
        let (dec, inc) = buttons(&mut r);
        assert_eq!(r.sh.app.studio.settings.audio.rec_offset, 0);
        click(&mut r, inc);
        click(&mut r, inc);
        click(&mut r, inc);
        click(&mut r, dec);
        assert_eq!(r.sh.app.studio.settings.audio.rec_offset, 2);
        assert_eq!(saved_offset(&r).as_deref(), Some("2"));
        if let Ok(dir) = std::env::var("YAMAAR_SHOTS") {
            r.sh.render();
            r.sh.save_png(&format!("{dir}/settings-rec-offset.png"))
                .unwrap();
        }
    }

    #[test]
    fn a_held_button_repeats_and_speeds_up_until_it_is_let_go() {
        let mut r = rig("hold", true, 0);
        let (_, inc) = buttons(&mut r);
        r.sh.app.mouse_down(inc.0, inc.1);
        r.sh.pump_settings();
        assert_eq!(
            r.sh.app.studio.settings.audio.rec_offset, 1,
            "one step at once"
        );
        r.sh.app.tick(0.2);
        assert_eq!(
            r.sh.app.studio.settings.audio.rec_offset, 1,
            "nothing before 300 ms"
        );
        r.sh.app.tick(0.15); // 350 ms: first repeat at 300 ms, next at 400 ms
        assert_eq!(r.sh.app.studio.settings.audio.rec_offset, 2);
        for _ in 0..100 {
            r.sh.app.tick(0.01);
        }
        let held = r.sh.app.studio.settings.audio.rec_offset;
        assert!(held > 12, "the repeat gets faster: {held}");
        r.sh.app.mouse_up_at(None);
        r.sh.app.tick(1.0);
        assert_eq!(
            r.sh.app.studio.settings.audio.rec_offset, held,
            "stops on release"
        );
    }

    #[test]
    fn the_offset_is_limited_to_the_page_range() {
        let mut r = rig("limit", true, 0);
        let (dec, _) = buttons(&mut r);
        r.sh.app.studio.settings.audio.rec_offset = -10_000;
        click(&mut r, dec);
        assert_eq!(r.sh.app.studio.settings.audio.rec_offset, -10_000);
    }

    #[test]
    fn a_saved_offset_comes_back_and_moves_the_next_take() {
        let mut r = rig("moves", true, 0);
        // 24000 samples = 0.5 s at 48 kHz (above the page's range, but the host accepts up to 100000)
        r.sh.app
            .studio
            .settings
            .requests
            .push(R::SetRecOffset(24_000));
        r.sh.pump_settings();
        assert_eq!(saved_offset(&r).as_deref(), Some("24000"));
        r.press_record();
        r.run_until("audio plays", |sh| sh.app.studio.view.playhead_beats > 1.5);
        r.press_record();
        r.run_until("written", |sh| !sh.is_recording());
        let p = r.sh.project().unwrap();
        // the take is moved 0.5 s earlier than where it was heard: it started a moment after beat 0, so the first
        // part of the file lies before the clip's start (the clip cannot start before the recording started)
        let hidden = p.clips[0].source_offset_seconds;
        assert!(hidden > 0.3, "{hidden}");
    }
}

#[test]
fn while_recording_the_arrangement_shows_a_growing_live_waveform_and_it_goes_away_afterwards() {
    let mut r = rig("live", true, 0);
    assert!(r.sh.app.studio.live_rec.is_none());
    r.press_record();
    // wait until the waveform is more than a beat long
    r.run_until("a live waveform appears", |sh| {
        sh.app.studio.live_rec.as_ref().is_some_and(|l| {
            l.peaks
                .first()
                .is_some_and(|(_, p)| p.len() as f64 * l.beats_per_peak > 1.0)
        })
    });
    let first = r.sh.app.studio.live_rec.clone().unwrap();
    assert_eq!(first.peaks.len(), 1, "one recording row");
    assert_eq!(first.peaks[0].0, 0, "the Vox row");
    assert!(
        first.peaks[0].1.iter().any(|v| *v > 0.0),
        "the scripted ramp is not silence"
    );
    if let Ok(dir) = std::env::var("YAMAAR_SHOTS") {
        r.sh.render();
        r.sh.save_png(&format!("{dir}/recording-live.png")).unwrap();
    }
    let n = first.peaks[0].1.len();
    r.run_until("it grows", |sh| {
        sh.app
            .studio
            .live_rec
            .as_ref()
            .is_some_and(|l| l.peaks[0].1.len() > n + 100)
    });
    r.press_record();
    r.run_until("written", |sh| !sh.is_recording());
    assert!(
        r.sh.app.studio.live_rec.is_none(),
        "gone when the take became a clip"
    );
}

#[test]
fn a_device_with_four_named_channels_lists_them_all_and_records_the_chosen_pair() {
    let names = ["channel 1", "channel 2", "channel 3", "channel 4"];
    let mut r = rig_with_inputs("four", true, 0, &names);
    let e = open_in_menu(&mut r);
    let texts: Vec<_> = e.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Input 1 (channel 1)",
            "Input 2 (channel 2)",
            "Input 3 (channel 3)",
            "Input 4 (channel 4)",
            "Inputs 1 + 2 (stereo)",
            "Inputs 3 + 4 (stereo)"
        ],
        "{e:?}"
    );
    choose(&mut r, "Inputs 3 + 4 (stereo)");
    let t = r.sh.project().unwrap().track(1).unwrap();
    assert_eq!((t.input_channel, t.input_stereo), (2, true));
    r.press_record();
    assert!(r.sh.is_recording(), "{}", r.sh.app.studio.status_message);
    r.run_until("audio plays", |sh| sh.app.studio.view.playhead_beats > 1.0);
    r.press_record();
    r.run_until("written", |sh| !sh.is_recording());
    let p = r.sh.project().unwrap();
    let wav = yamaar_media::wav::read(&std::fs::read(&p.assets[0].path).unwrap()).unwrap();
    assert_eq!(wav.channels.len(), 2);
    // the test device delivers (frame + 0.5 * channel) / 100000: channel 3 is 0.5 frame after channel 2
    let (l, rr) = (&wav.channels[0], &wav.channels[1]);
    for k in [1000usize, 2000, 3000] {
        assert!(
            ((rr[k] - l[k]) - 0.5e-5).abs() < 1.5e-7,
            "right is channel 4, left channel 3: {} vs {}",
            l[k],
            rr[k]
        );
    }
    assert!(l[2000] > 0.0099, "the ramp, not silence: {}", l[2000]);
}

#[test]
fn a_saved_input_beyond_the_devices_channels_is_still_marked_not_on_this_device() {
    let mut r = rig_with_inputs("beyond", true, 5, &["", "", "", ""]);
    let e = open_in_menu(&mut r);
    assert!(
        e.iter().any(|e| e.0 == "Input 6 (not on this device)"),
        "{e:?}"
    );
}

#[test]
fn the_audio_page_counts_open_inputs_only_after_a_recording_has_opened_them() {
    let names = ["channel 1", "channel 2", "channel 3", "channel 4"];
    let mut r = rig_with_inputs("openinputs", true, 0, &names);
    let page = |r: &Rig| {
        let live = r.sh.live_output_latency();
        r.sh.devices().expect("devices").audio_view(live).info
    };
    let before = page(&r);
    assert!(before.contains("Output latency "), "{before}");
    assert!(
        before.contains(
            "the output figure is measured or estimated; the input figure's source is not shown"
        ),
        "{before}"
    );
    assert!(before.contains("Open inputs: 0"), "{before}");
    r.press_record();
    assert!(r.sh.is_recording(), "{}", r.sh.app.studio.status_message);
    r.run_until("audio plays", |sh| sh.app.studio.view.playhead_beats > 1.0);
    let during = page(&r);
    assert!(during.contains("Open inputs: 4"), "{during}");
    assert!(during.contains("Recorded takes are moved by "), "{during}");
    r.press_record();
    r.run_until("written", |sh| !sh.is_recording());
}
