//! Renders the Audio and MIDI pages into DIR. These are OUR renders; no capture of the original's Settings pages exists.
//! `real-*.png`: the operating system's devices of THIS machine (back-ends `default_backend`; here only ALSA's null
//! device and the virtual raw-MIDI port, no hardware). `double-*.png`: scripted TEST DOUBLES with made-up names, to show
//! the layout with several devices; they are not real devices and are named as such in the file name.
//! `cargo run -p yamaar-gui-tests --example devices_dump -- DIR`
use std::sync::{Arc, Mutex};
use yamaar_app::device_host::DeviceHost;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_midi_io::scripted::Scripted;

fn shot(sh: &mut StudioShell, kind: i32, path: &str) {
    sh.app.show_settings_section(kind);
    sh.render();
    sh.save_png(path).expect("write png");
}

fn main() {
    let dir = std::env::args().nth(1).expect("output dir");
    std::fs::create_dir_all(&dir).unwrap();
    let _ = Arc::new(Mutex::new(0));
    let Some(mut sh) = StudioShell::headless_scaled(1480, 900, 1.0) else {
        eprintln!("no system font");
        return;
    };
    sh.install_devices(DeviceHost::real(None));
    shot(&mut sh, 0, &format!("{dir}/real-audio.png"));
    // the first connected input of this machine (ALSA's null device) chosen in the Input device box
    sh.app
        .studio
        .settings
        .requests
        .push(yamaar_ui::settings::SettingsRequest::SetInput(Some(0)));
    sh.pump_settings();
    shot(&mut sh, 0, &format!("{dir}/real-audio-input-chosen.png"));
    shot(&mut sh, 1, &format!("{dir}/real-midi.png"));

    let Some(mut sh) = StudioShell::headless_scaled(1480, 900, 1.0) else {
        return;
    };
    let midi = Scripted::new();
    midi.add_input("k", "Test double keyboard");
    midi.add_input("p", "Test double pads");
    midi.0
        .lock()
        .unwrap()
        .outputs
        .push(yamaar_midi_io::scripted::port("o", "Test double synth"));
    sh.install_devices(DeviceHost::with_backends(
        Box::new(ManualBackend::default()),
        Box::new(midi.clone()),
        None,
    ));
    midi.remove_input("p");
    sh.devices_mut().unwrap().refresh_now();
    sh.sync_device_views();
    shot(&mut sh, 0, &format!("{dir}/double-audio.png"));
    shot(&mut sh, 1, &format!("{dir}/double-midi.png"));

    // two made-up capture devices, the second one chosen
    let Some(mut sh) = StudioShell::headless_scaled(1480, 900, 1.0) else {
        return;
    };
    let info = |id: &str, name: &str, default| yamaar_audio_io::DeviceInfo {
        id: id.into(),
        name: name.into(),
        backend: "manual",
        is_default: default,
        ..Default::default()
    };
    let audio = ManualBackend {
        inputs: vec![
            info("in0", "Test double microphone", true),
            info("in1", "Test double line input", false),
        ],
        ..Default::default()
    };
    sh.install_devices(DeviceHost::with_backends(
        Box::new(audio),
        Box::new(Scripted::new()),
        None,
    ));
    sh.app
        .studio
        .settings
        .requests
        .push(yamaar_ui::settings::SettingsRequest::SetInput(Some(1)));
    sh.pump_settings();
    shot(&mut sh, 0, &format!("{dir}/double-audio-two-inputs.png"));
}
