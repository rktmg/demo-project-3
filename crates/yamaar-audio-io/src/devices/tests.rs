//! Device management against a scripted back-end (a TEST DOUBLE: it reports exactly what a test puts in it; nothing
//! here says anything about real sound hardware).

use super::*;
use crate::device::{AudioCallback, OutputStream, StreamConfig};
use crate::error::{AudioError, AudioResult};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct World {
    outputs: Vec<DeviceInfo>,
    inputs: Vec<DeviceInfo>,
    /// id -> (rates, buffers)
    caps: Vec<(String, Vec<u32>, Vec<u32>)>,
    fail_list: bool,
    /// The device plays already and refuses to be asked.
    busy: bool,
    /// What the inputs accept (empty = they cannot be asked).
    input_rates: Vec<u32>,
    fail_inputs: bool,
}

#[derive(Clone)]
struct Fake(Arc<Mutex<World>>);

fn info(id: &str, name: &str, default: bool) -> DeviceInfo {
    DeviceInfo {
        id: id.into(),
        name: name.into(),
        backend: "fake",
        is_default: default,
        ..Default::default()
    }
}

impl AudioBackend for Fake {
    fn name(&self) -> &'static str {
        "fake"
    }
    fn list_devices(&self) -> AudioResult<Vec<DeviceInfo>> {
        let w = self.0.lock().unwrap();
        if w.fail_list {
            return Err(AudioError::BackendUnavailable("service not running".into()));
        }
        Ok(w.outputs.clone())
    }
    fn list_inputs(&self) -> AudioResult<Vec<DeviceInfo>> {
        let w = self.0.lock().unwrap();
        if w.fail_inputs {
            return Err(AudioError::BackendUnavailable("no input service".into()));
        }
        Ok(w.inputs.clone())
    }
    fn input_capabilities(&self, _: &str) -> AudioResult<Capabilities> {
        let w = self.0.lock().unwrap();
        if w.input_rates.is_empty() {
            return Err(AudioError::Unsupported("test double".into()));
        }
        Ok(Capabilities {
            sample_rates: w.input_rates.clone(),
            buffer_sizes: vec![],
        })
    }
    fn capabilities(&self, id: Option<&str>) -> AudioResult<Capabilities> {
        let w = self.0.lock().unwrap();
        if w.busy {
            return Err(AudioError::OpenFailed("Device or resource busy".into()));
        }
        let id = match id {
            Some(i) => i.to_string(),
            None => w
                .outputs
                .iter()
                .find(|d| d.is_default)
                .map(|d| d.id.clone())
                .unwrap_or_default(),
        };
        w.caps
            .iter()
            .find(|c| c.0 == id)
            .map(|c| Capabilities {
                sample_rates: c.1.clone(),
                buffer_sizes: c.2.clone(),
            })
            .ok_or(AudioError::DeviceNotFound(id))
    }
    fn open_output(
        &self,
        _: Option<&str>,
        _: StreamConfig,
        _: Box<dyn AudioCallback>,
    ) -> AudioResult<Box<dyn OutputStream>> {
        Err(AudioError::Unsupported("test double".into()))
    }
}

fn world() -> (Fake, Arc<Mutex<World>>) {
    let w = Arc::new(Mutex::new(World {
        outputs: vec![
            info("a", "Speakers", true),
            info("b", "USB Interface", false),
        ],
        inputs: vec![info("mic", "Microphone", true)],
        caps: vec![
            ("a".into(), vec![44100, 48000], vec![128, 256, 512]),
            ("b".into(), vec![48000, 96000], vec![64, 128, 512]),
        ],
        fail_list: false,
        busy: false,
        input_rates: Vec::new(),
        fail_inputs: false,
    }));
    (Fake(w.clone()), w)
}

#[test]
fn the_list_is_what_the_backend_reports_and_nothing_else() {
    let (f, _) = world();
    let m = Manager::new(Box::new(f), Setup::default());
    let names: Vec<_> = m.outputs().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Speakers", "USB Interface"]);
    assert_eq!(m.inputs().len(), 1);
    assert!(m.outputs().iter().all(|e| e.present));
    // the default device's capabilities are known
    assert_eq!(
        m.capabilities().as_ref().unwrap().sample_rates,
        [44100, 48000]
    );
}

#[test]
fn an_empty_system_gives_an_honest_error_not_a_made_up_device() {
    let (f, w) = world();
    w.lock().unwrap().outputs.clear();
    let m = Manager::new(Box::new(f), Setup::default());
    assert!(m.outputs().is_empty());
    assert_eq!(
        m.capabilities().as_ref().unwrap_err(),
        "no audio output device was found"
    );
}

#[test]
fn a_back_end_that_cannot_list_is_reported() {
    let (f, w) = world();
    w.lock().unwrap().fail_list = true;
    let m = Manager::new(Box::new(f), Setup::default());
    assert!(m
        .list_error
        .as_deref()
        .unwrap()
        .contains("service not running"));
    assert!(m.outputs().is_empty());
}

#[test]
fn choosing_a_device_a_rate_and_a_buffer_validates_against_the_device() {
    let (f, _) = world();
    let mut m = Manager::new(Box::new(f), Setup::default());
    // 96 kHz is not accepted by the default device
    assert!(m.choose(Choice::Rate(96000)).unwrap_err().contains("96000"));
    assert_eq!(m.wanted, Setup::default());
    // switching to the interface: 48 kHz / 512 are accepted there, so they are kept (0 = defaults)
    let s = m.choose(Choice::Device(Some("b".into()))).unwrap();
    assert_eq!(s.device.as_deref(), Some("b"));
    assert_eq!(
        m.capabilities().as_ref().unwrap().sample_rates,
        [48000, 96000]
    );
    assert!(m.choose(Choice::Rate(96000)).is_ok());
    assert!(m.choose(Choice::Buffer(100)).unwrap_err().contains("100"));
    assert!(m.choose(Choice::Buffer(64)).is_ok());
    // unknown device
    assert!(m
        .choose(Choice::Device(Some("zzz".into())))
        .unwrap_err()
        .contains("unknown"));
    assert_eq!(m.wanted.device.as_deref(), Some("b"));
    assert_eq!((m.wanted.sample_rate, m.wanted.buffer), (96000, 64));
}

#[test]
fn switching_device_drops_numbers_the_new_device_does_not_accept() {
    let (f, _) = world();
    let mut m = Manager::new(
        Box::new(f),
        Setup {
            device: Some("b".into()),
            sample_rate: 96000,
            buffer: 64,
            ..Default::default()
        },
    );
    let s = m.choose(Choice::Device(Some("a".into()))).unwrap();
    assert_eq!(
        (s.sample_rate, s.buffer),
        (0, 0),
        "96000 / 64 are not accepted by Speakers"
    );
    assert_eq!(m.validate(&s), Ok(()));
}

#[test]
fn a_saved_device_that_is_gone_falls_back_to_the_default_and_says_so() {
    let (f, w) = world();
    let m = Manager::new(
        Box::new(f.clone()),
        Setup {
            device: Some("b".into()),
            sample_rate: 96000,
            buffer: 64,
            ..Default::default()
        },
    );
    assert_eq!(m.resolve().device.as_deref(), Some("b"));
    w.lock().unwrap().outputs.retain(|d| d.id != "b");
    let mut m = Manager::new(
        Box::new(f),
        Setup {
            device: Some("b".into()),
            sample_rate: 96000,
            buffer: 64,
            ..Default::default()
        },
    );
    // never seen in this session: unknown -> default with a note
    let r = m.resolve();
    assert_eq!(r.device, None);
    assert!(r.note.as_deref().unwrap().contains("not available"));
    assert_eq!(
        (r.sample_rate, r.buffer),
        (48000, 128),
        "nearest accepted values on the default device"
    );
    // the saved choice itself is untouched until the user picks something
    assert_eq!(m.wanted.device.as_deref(), Some("b"));
    assert!(m.validate(&m.wanted.clone()).is_err());
    let _ = m.refresh();
}

#[test]
fn a_device_that_disappears_keeps_its_place_and_returns_to_it() {
    let (f, w) = world();
    let mut m = Manager::new(
        Box::new(f),
        Setup {
            device: Some("b".into()),
            sample_rate: 0,
            buffer: 0,
            ..Default::default()
        },
    );
    assert_eq!(m.effective_device_id().as_deref(), Some("b"));
    let removed = w.lock().unwrap().outputs.remove(1);
    assert!(m.refresh(), "a change is reported");
    assert_eq!(m.outputs().len(), 2, "the entry stays");
    assert!(!m.outputs()[1].present);
    assert_eq!(
        m.effective_device_id(),
        None,
        "the default is used meanwhile"
    );
    assert!(m
        .validate(&Setup {
            device: Some("b".into()),
            ..Setup::default()
        })
        .unwrap_err()
        .contains("not connected"));
    assert!(!m.refresh(), "no change, no report");
    w.lock().unwrap().outputs.push(removed);
    assert!(m.refresh());
    assert!(m.outputs()[1].present);
    assert_eq!(
        m.effective_device_id().as_deref(),
        Some("b"),
        "the old choice is back"
    );
    assert_eq!(m.outputs().len(), 2, "no duplicate");
}

#[test]
fn defaults_zero_means_the_engine_defaults_and_must_be_accepted() {
    let (f, w) = world();
    let m = Manager::new(Box::new(f), Setup::default());
    assert_eq!(m.validate(&Setup::default()), Ok(()));
    w.lock().unwrap().caps[0] = ("a".into(), vec![44100], vec![256]);
    let (f2, _) = (Fake(w.clone()), ());
    let m = Manager::new(Box::new(f2), Setup::default());
    assert!(m.validate(&Setup::default()).is_err());
    let r = m.resolve();
    assert_eq!((r.sample_rate, r.buffer), (44100, 256));
    assert!(r.note.is_some());
}

#[test]
fn an_input_can_only_be_chosen_from_the_list_and_none_is_allowed() {
    let (f, _) = world();
    let mut m = Manager::new(Box::new(f), Setup::default());
    assert_eq!(
        m.choose(Choice::Input(Some("mic".into())))
            .unwrap()
            .input
            .as_deref(),
        Some("mic")
    );
    assert_eq!(m.wanted.input.as_deref(), Some("mic"));
    assert!(m
        .choose(Choice::Input(Some("nope".into())))
        .unwrap_err()
        .contains("unknown audio input"));
    assert_eq!(
        m.wanted.input.as_deref(),
        Some("mic"),
        "a refused choice changes nothing"
    );
    assert_eq!(m.choose(Choice::Input(None)).unwrap().input, None);
}

#[test]
fn choosing_an_input_does_not_depend_on_the_output_device() {
    let (f, w) = world();
    w.lock().unwrap().outputs.clear(); // no output at all
    let mut m = Manager::new(Box::new(f), Setup::default());
    assert!(m.choose(Choice::Input(Some("mic".into()))).is_ok());
    assert_eq!(m.resolve().input.as_deref(), Some("mic"));
}

#[test]
fn a_saved_input_that_disappears_resolves_to_none_with_a_note_and_comes_back() {
    let (f, w) = world();
    let mut m = Manager::new(
        Box::new(f),
        Setup {
            input: Some("mic".into()),
            ..Setup::default()
        },
    );
    assert_eq!(m.resolve().input.as_deref(), Some("mic"));
    let gone = w.lock().unwrap().inputs.remove(0);
    assert!(m.refresh());
    let r = m.resolve();
    assert_eq!(r.input, None);
    assert!(r.note.unwrap().contains("Microphone"));
    assert!(m
        .choose(Choice::Input(Some("mic".into())))
        .unwrap_err()
        .contains("not connected"));
    assert_eq!(
        m.wanted.input.as_deref(),
        Some("mic"),
        "the saved choice is kept"
    );
    w.lock().unwrap().inputs.push(gone);
    m.refresh();
    assert_eq!(m.resolve().input.as_deref(), Some("mic"));
}

/// ALSA hardware that plays our stream says "busy" when it is asked: what it accepts stays known, so the rate can still be changed.
#[test]
fn a_device_that_is_busy_with_our_own_stream_keeps_its_known_rates() {
    let (f, w) = world();
    let mut m = Manager::new(Box::new(f), Setup::default());
    w.lock().unwrap().busy = true;
    assert!(!m.refresh(), "nothing changed");
    assert_eq!(
        m.capabilities().as_ref().unwrap().sample_rates,
        [44100, 48000]
    );
    assert_eq!(m.choose(Choice::Rate(44100)).unwrap().sample_rate, 44100);
    // a device that was never asked is not guessed at
    assert!(m
        .choose(Choice::Device(Some("b".into())))
        .unwrap_err()
        .contains("busy"));
}

#[test]
fn a_new_rate_is_checked_against_the_chosen_input_too() {
    let (f, w) = world();
    w.lock().unwrap().input_rates = vec![48000];
    let mut m = Manager::new(Box::new(f), Setup::default());
    m.choose(Choice::Input(Some("mic".into()))).unwrap();
    let e = m.choose(Choice::Rate(44100)).unwrap_err();
    assert!(e.contains("\"Microphone\" does not accept 44100 Hz"), "{e}");
    assert_eq!(m.wanted.sample_rate, 0, "nothing changed");
    // without the input there is nothing against it
    m.choose(Choice::Input(None)).unwrap();
    m.choose(Choice::Rate(44100)).unwrap();
    // an input that cannot be asked is not refused on a guess
    w.lock().unwrap().input_rates.clear();
    m.choose(Choice::Input(Some("mic".into()))).unwrap();
    assert!(m.choose(Choice::Rate(48000)).is_ok());
}

/// Everything that is wrong is said, not only the first thing.
#[test]
fn several_problems_are_all_reported() {
    let (f, w) = world();
    {
        let mut w = w.lock().unwrap();
        w.caps[0] = ("a".into(), vec![44100], vec![256]);
        w.input_rates = vec![96000];
    }
    let saved = |input: &str| Setup {
        device: Some("gone".into()),
        device_name: Some("Old Interface".into()),
        input: Some(input.into()),
        sample_rate: 96000,
        buffer: 64,
        ..Default::default()
    };
    let note = Manager::new(Box::new(f.clone()), saved("lost"))
        .resolve()
        .note
        .unwrap();
    for part in [
        "\"Old Interface\" is not available",
        "does not accept 96000 Hz; using 44100",
        "a buffer of 64 samples; using 256",
        "the input \"lost\" is not connected",
    ] {
        assert!(note.contains(part), "{part} in {note}");
    }
    // the input is there, but not at the rate the default device has
    let note = Manager::new(Box::new(f), saved("mic"))
        .resolve()
        .note
        .unwrap();
    assert!(
        note.contains("\"Microphone\" does not accept 44100 Hz"),
        "{note}"
    );
}

#[test]
fn inputs_that_cannot_be_listed_are_an_error_not_an_empty_list() {
    let (f, w) = world();
    w.lock().unwrap().fail_inputs = true;
    let mut m = Manager::new(Box::new(f), Setup::default());
    assert!(m
        .input_error
        .as_deref()
        .unwrap()
        .contains("no input service"));
    w.lock().unwrap().fail_inputs = false;
    m.refresh();
    assert_eq!(m.input_error, None);
}
