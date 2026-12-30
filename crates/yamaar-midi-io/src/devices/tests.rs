//! Device model against the scripted TEST DOUBLE. Nothing here touches real MIDI hardware.

use super::*;
use crate::scripted::Scripted;

type Log = Arc<Mutex<Vec<Message>>>;

fn rig(disabled: &[&str]) -> (Scripted, MidiDevices, Log) {
    let s = Scripted::new();
    s.add_input("k", "Keystation");
    s.add_input("p", "Pad Controller");
    let log: Log = Arc::default();
    let l2 = log.clone();
    let m = MidiDevices::new(
        Box::new(s.clone()),
        disabled.iter().map(|x| x.to_string()).collect(),
        Arc::new(move |_, m| l2.lock().unwrap().push(m)),
    );
    (s, m, log)
}

#[test]
fn discovery_lists_the_real_ports_by_name_and_opens_them() {
    let (s, mut m, _) = rig(&[]);
    assert!(m.refresh());
    let names: Vec<_> = m.inputs().iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["Keystation", "Pad Controller"]);
    assert!(s.is_open("k") && s.is_open("p"));
    assert!(!m.refresh(), "nothing changed, nothing reported");
    assert_eq!(s.opens(), 2, "no reopening");
}

#[test]
fn no_devices_is_an_empty_list_not_a_made_up_one() {
    let s = Scripted::new();
    let mut m = MidiDevices::new(Box::new(s), vec![], Arc::new(|_, _| {}));
    m.refresh();
    assert!(m.inputs().is_empty() && m.outputs().is_empty() && m.list_error().is_none());
}

#[test]
fn a_back_end_failure_is_reported() {
    let s = Scripted::new();
    s.0.lock().unwrap().fail_list = Some("ALSA is not installed".into());
    let mut m = MidiDevices::new(Box::new(s), vec![], Arc::new(|_, _| {}));
    assert!(m.refresh());
    assert_eq!(m.list_error(), Some("ALSA is not installed"));
}

#[test]
fn saved_disabled_inputs_stay_closed() {
    let (s, mut m, _) = rig(&["p"]);
    m.refresh();
    assert!(s.is_open("k") && !s.is_open("p"));
    assert!(!m.inputs()[1].enabled);
}

#[test]
fn an_open_failure_is_kept_per_device_and_does_not_stop_the_others() {
    let (s, mut m, _) = rig(&[]);
    s.0.lock().unwrap().fail_open.push("k".into());
    m.refresh();
    assert_eq!(m.inputs()[0].error.as_deref(), Some("device is busy"));
    assert!(s.is_open("p"));
}

#[test]
fn notes_arrive_with_pitch_velocity_and_channel() {
    let (s, mut m, log) = rig(&[]);
    m.refresh();
    s.inject("k", &[0x91, 64, 99, 0x81, 64, 0]);
    let v = log.lock().unwrap().clone();
    assert_eq!(v, [Message::new(0x91, 64, 99), Message::new(0x81, 64, 0)]);
    assert_eq!(m.held_notes(), 0);
}

#[test]
fn non_channel_messages_are_ignored() {
    let (s, mut m, log) = rig(&[]);
    m.refresh();
    s.inject("k", &[0xf0, 1, 2, 0xf7, 0xf8, 0xfe]);
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn unplugging_a_device_releases_its_held_notes() {
    let (s, mut m, log) = rig(&[]);
    m.refresh();
    s.inject("k", &[0x90, 60, 100, 0x92, 64, 80]);
    assert_eq!(m.held_notes(), 2);
    let gone = s.remove_input("k").unwrap();
    assert!(m.refresh());
    assert_eq!(m.held_notes(), 0);
    let v = log.lock().unwrap().clone();
    assert!(v.contains(&Message::new(0x80, 60, 0)) && v.contains(&Message::new(0x82, 64, 0)));
    assert!(!m.inputs()[0].present && !m.inputs()[0].is_open());
    assert_eq!(m.inputs().len(), 2, "the entry keeps its place");
    // back again: same entry, reopened
    s.readd_input(gone);
    assert!(m.refresh());
    assert!(m.inputs()[0].present && m.inputs()[0].is_open());
    assert_eq!(m.inputs().len(), 2);
    s.inject("k", &[0x90, 60, 100]);
    assert_eq!(m.held_notes(), 1);
}

#[test]
fn switching_an_input_off_releases_notes_and_is_remembered_for_saving() {
    let (s, mut m, _) = rig(&[]);
    m.refresh();
    s.inject("p", &[0x90, 40, 100]);
    let d = m.set_enabled(1, false).unwrap().to_vec();
    assert_eq!(d, ["p"]);
    assert!(!s.is_open("p"));
    assert_eq!(m.held_notes(), 0);
    assert!(
        !s.inject("p", &[0x90, 41, 100]),
        "a closed port delivers nothing"
    );
    let d = m.set_enabled(1, true).unwrap().to_vec();
    assert!(d.is_empty() && s.is_open("p"));
}

#[test]
fn an_absent_input_cannot_be_switched_on() {
    let (s, mut m, _) = rig(&[]);
    m.refresh();
    s.remove_input("p");
    m.refresh();
    assert!(m
        .set_enabled(1, true)
        .unwrap_err()
        .contains("not connected"));
    assert!(m.set_enabled(9, true).is_err());
}

#[test]
fn a_lost_handle_is_closed_and_reopened_when_the_device_returns() {
    let (s, mut m, _) = rig(&[]);
    m.refresh();
    s.inject("k", &[0x90, 60, 100]);
    let gone = s.remove_input("k").unwrap();
    s.readd_input(gone); // unplugged and replugged between two refreshes
    m.refresh();
    assert_eq!(
        m.held_notes(),
        0,
        "the notes of the dead handle were released"
    );
    assert!(m.inputs()[0].is_open());
}

#[test]
fn repeated_presses_count_and_release_one_by_one() {
    let (s, mut m, _) = rig(&[]);
    m.refresh();
    s.inject("k", &[0x90, 60, 100, 0x90, 60, 100]);
    assert_eq!(m.held_notes(), 1);
    s.inject("k", &[0x80, 60, 0]);
    assert_eq!(m.held_notes(), 1, "one of two presses still held");
    s.inject("k", &[0x80, 60, 0]);
    assert_eq!(m.held_notes(), 0);
    s.inject("k", &[0x80, 60, 0]);
    assert_eq!(m.held_notes(), 0, "a stray note-off does not underflow");
}

#[test]
fn dropping_the_model_closes_ports_and_releases_notes() {
    let (s, mut m, log) = rig(&[]);
    m.refresh();
    s.inject("k", &[0x90, 60, 100]);
    drop(m);
    assert!(!s.is_open("k"));
    assert!(log.lock().unwrap().contains(&Message::new(0x80, 60, 0)));
}

#[test]
fn outputs_are_listed_and_marked_absent_when_gone() {
    let (s, mut m, _) = rig(&[]);
    s.0.lock()
        .unwrap()
        .outputs
        .push(crate::scripted::port("o", "Synth Out"));
    m.refresh();
    assert_eq!(m.outputs()[0].name, "Synth Out");
    s.0.lock().unwrap().outputs.clear();
    assert!(m.refresh());
    assert!(!m.outputs()[0].present);
}

#[test]
fn an_opened_output_receives_what_is_sent_and_reports_failure_and_unplugging() {
    let (s, m, _) = rig(&[]);
    s.add_output("o", "Synth Out");
    let mut h = m.open_output("o").expect("opens");
    assert!(h.send(&[0x90, 60, 100]));
    assert_eq!(s.sent_to("o"), vec![vec![0x90, 60, 100]]);
    s.0.lock().unwrap().fail_send.push("o".into());
    assert!(!h.send(&[0x80, 60, 0]), "a failed write is reported");
    assert!(!h.lost());
    s.0.lock().unwrap().outputs.clear();
    assert!(h.lost(), "an unplugged port is reported lost");
    assert!(
        m.open_output("nope").is_err(),
        "an unknown output is an error, not a panic"
    );
}

#[test]
fn every_message_says_which_input_it_came_from_and_releases_name_none() {
    let s = Scripted::new();
    s.add_input("k", "Keystation");
    s.add_input("p", "Pad Controller");
    let log: Arc<Mutex<Vec<(Option<usize>, Message)>>> = Arc::default();
    let l2 = log.clone();
    let mut m = MidiDevices::new(
        Box::new(s.clone()),
        vec![],
        Arc::new(move |d, m| l2.lock().unwrap().push((d, m))),
    );
    m.refresh();
    s.inject("p", &[0x90, 40, 100]);
    s.inject("k", &[0x93, 60, 90]);
    s.remove_input("p");
    m.refresh();
    let v = log.lock().unwrap().clone();
    assert_eq!(v[0], (Some(1), Message::new(0x90, 40, 100)));
    assert_eq!(v[1], (Some(0), Message::new(0x93, 60, 90)));
    assert_eq!(
        v[2],
        (None, Message::new(0x80, 40, 0)),
        "a release names no input"
    );
}

#[test]
fn unplugging_a_device_lifts_its_pedals_and_centres_its_pitch_wheel() {
    let (s, mut m, log) = rig(&[]);
    m.refresh();
    // sustain on channel 1, sostenuto on 3, the wheel bent on 6
    s.inject("k", &[0xb0, 64, 127, 0xb2, 66, 100, 0xe5, 0, 100]);
    // one that was let go of again is left alone
    s.inject("k", &[0xb1, 64, 127, 0xb1, 64, 0]);
    s.remove_input("k").unwrap();
    log.lock().unwrap().clear();
    m.refresh();
    let v = log.lock().unwrap().clone();
    assert_eq!(
        v,
        [
            Message::new(0xb0, 64, 0),
            Message::new(0xb2, 66, 0),
            Message::new(0xe5, 0, 64),
        ]
    );
    // and only once
    log.lock().unwrap().clear();
    m.release_all();
    assert!(log.lock().unwrap().is_empty());
}
