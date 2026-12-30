//! The Linux back-end against REAL sound servers: a private PulseAudio, PipeWire and jackd (its `dummy` driver) are started by
//! the tests with virtual devices, in their own directory, and stopped again. This proves the client code (library, protocol,
//! structs, streams, hot-plug); it says nothing about sound cards. A program that is not installed skips its test with a message.
#![cfg(target_os = "linux")]

use std::process::{Child, Command};
use std::sync::atomic::{AtomicU64, Ordering::*};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use yamaar_audio_io::devices::{Choice, Manager, Setup};
use yamaar_audio_io::linux::LinuxBackend;
use yamaar_audio_io::*;

#[path = "support/servers.rs"]
mod servers;
use servers::*;

struct Tone(u64);
impl AudioCallback for Tone {
    fn process(&mut self, out: &mut [f32], ch: usize) {
        for f in out.chunks_mut(ch) {
            f.fill((self.0 as f32 * 0.05).sin() * 0.5);
            self.0 += 1;
        }
    }
}

#[derive(Clone, Default)]
struct Heard(Arc<(AtomicU64, AtomicU64)>);
impl InputCallback for Heard {
    fn process(&mut self, x: &[f32], ch: usize) {
        self.0 .0.fetch_add((x.len() / ch) as u64, Relaxed);
        let peak = x.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        self.0 .1.fetch_max((peak * 1e6) as u64, Relaxed);
    }
}

fn offered(m: &Manager, d: Direction) -> Vec<String> {
    m.rows(d).into_iter().map(|r| r.label).collect()
}

/// Plays a tone and records it at the same time; returns the peak of what was recorded.
fn round_trip(b: &LinuxBackend, out: Option<&str>, input: Option<&str>, cfg: StreamConfig) -> f32 {
    let heard = Heard::default();
    let mut o = b.open_output(out, cfg, Box::new(Tone(0))).unwrap();
    let mut i = b.open_input(input, cfg, Box::new(heard.clone())).unwrap();
    o.start().unwrap();
    i.start().unwrap();
    wait_for("the tone comes back", || {
        assert!(o.take_error().is_none() && i.take_error().is_none());
        heard.0 .1.load(Relaxed) > 400_000
    });
    assert!(heard.0 .0.load(Relaxed) > 0);
    o.stop().unwrap();
    i.stop().unwrap();
    heard.0 .1.load(Relaxed) as f32 / 1e6
}

const CFG: StreamConfig = StreamConfig {
    sample_rate: 48000,
    channels: 2,
    period_frames: 256,
};

#[test]
fn pulseaudio_lists_plays_records_and_follows_devices_that_come_and_go() {
    let _one = alone();
    if !installed("pulseaudio") || !installed("pactl") {
        return;
    }
    let server = pulseaudio();
    pactl(&["set-default-sink", "desk"]).unwrap();
    let mut m = Manager::new(Box::new(LinuxBackend::new()), Setup::default());
    assert_eq!(m.backend_name(), "pulseaudio");
    // the server's own names in its own order; no monitor among the inputs
    assert_eq!(
        offered(&m, Direction::Output),
        ["Desk Speakers", "USB Interface"]
    );
    assert_eq!(offered(&m, Direction::Input), ["Desk Mic"]);
    assert_eq!(
        m.default_entry(Direction::Output).unwrap().name,
        "Desk Speakers"
    );
    // made by software, and known as such: never taken for hardware
    for d in [Direction::Output, Direction::Input] {
        for e in m.entries(d).iter().filter(|e| e.offered) {
            assert_eq!(e.kind, DeviceKind::Virtual, "{e:?}");
        }
    }
    let t = Instant::now();
    for _ in 0..20 {
        assert!(!m.poll(), "nothing changed");
    }
    eprintln!("one look takes {:?}", t.elapsed() / 20);
    // identity is the server's name of the device, not the shown one
    m.choose(Choice::Device(Some("pulse:usb".into()))).unwrap();
    m.choose(Choice::Input(Some("pulse:mic".into()))).unwrap();
    assert_eq!(m.wanted.device_name.as_deref(), Some("USB Interface"));

    let b = LinuxBackend::new();
    assert_eq!(b.input_channel_names(Some("pulse:mic")).unwrap().len(), 2);
    let peak = round_trip(&b, Some("pulse:desk"), Some("pulse:mic"), CFG);
    assert!((0.4..0.6).contains(&peak), "{peak}");
    // the default output is the one the system says
    round_trip(&b, None, Some("pulse:mic"), CFG);
    assert!(matches!(
        b.open_output(Some("pulse:nothing"), CFG, Box::new(Tone(0))),
        Err(AudioError::DeviceNotFound(_))
    ));

    // the default changes while the program runs
    pactl(&["set-default-sink", "usb"]).unwrap();
    assert!(m.poll());
    assert_eq!(
        m.default_entry(Direction::Output).unwrap().name,
        "USB Interface"
    );

    // the chosen device is unplugged, and comes back
    let modules = pactl(&["list", "short", "modules"]).unwrap();
    let id = modules
        .lines()
        .find(|l| l.contains("sink_name=usb"))
        .and_then(|l| l.split('\t').next())
        .unwrap()
        .to_string();
    pactl(&["unload-module", &id]).unwrap();
    assert!(m.poll());
    let r = m.resolve();
    assert_eq!(r.device, None);
    assert!(r
        .note
        .unwrap()
        .contains("\"USB Interface\" is not available"));
    let row = &m.rows(Direction::Output)[1];
    assert_eq!(
        (row.label.as_str(), row.available),
        ("USB Interface", false)
    );
    let mut args = vec!["load-module", "module-null-sink"];
    args.extend([
        "sink_name=usb",
        "sink_properties=\"device.description='USB Interface'\"",
    ]);
    pactl(&args).unwrap();
    assert!(m.poll());
    assert_eq!(m.resolve().device.as_deref(), Some("pulse:usb"));

    // the server stops while a stream plays: an error, no crash, and the list is ALSA's again
    let mut o = b.open_output(None, CFG, Box::new(Tone(0))).unwrap();
    o.start().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    drop(server);
    wait_for("the stream reports the lost server", || {
        o.take_error().is_some()
    });
    m.poll();
    assert_eq!(m.backend_name(), "alsa");
    assert_eq!(m.resolve().device, None);
}

/// Records what arrives, with a mark for the moment after which nothing must arrive.
#[derive(Clone, Default)]
struct Level(Arc<Mutex<Vec<f32>>>);
impl InputCallback for Level {
    fn process(&mut self, x: &[f32], _: usize) {
        let p = x.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        self.0.lock().unwrap().push(p);
    }
}

struct Loud(f32, u64);
impl AudioCallback for Loud {
    fn process(&mut self, out: &mut [f32], ch: usize) {
        for f in out.chunks_mut(ch) {
            f.fill((self.1 as f32 * 0.05).sin() * self.0);
            self.1 += 1;
        }
    }
}

/// Two outputs `a` (loud) and `b` (quiet), a microphone that hears each one, and the other microphone as the system's default:
/// what servers do when a device goes is to move its streams there. A chosen device must never be replaced like that.
fn a_chosen_device_is_never_replaced() {
    let b = LinuxBackend::new();
    b.list_devices().unwrap();
    let open = |id: &str, level: f32| {
        let mut o = b
            .open_output(Some(id), CFG, Box::new(Loud(level, 0)))
            .unwrap();
        o.start().unwrap();
        o
    };
    let (mut a_out, mut b_out) = (open("pulse:a", 0.8), open("pulse:b", 0.2));
    let heard = Level::default();
    let mut mic = b
        .open_input(Some("pulse:mic_a"), CFG, Box::new(heard.clone()))
        .unwrap();
    mic.start().unwrap();
    wait_for("the loud tone", || {
        heard.0.lock().unwrap().last().is_some_and(|p| *p > 0.7)
    });
    assert_eq!(mic.device_id().as_deref(), Some("pulse:mic_a"));
    assert_eq!(a_out.device_id().as_deref(), Some("pulse:a"));
    assert!(["pulseaudio", "pipewire"].contains(&mic.driver()));

    // the microphone goes: an error at once, and not one period from the other microphone
    heard.0.lock().unwrap().clear();
    unplug("mic_a");
    let mut error = None;
    wait_for("the lost microphone is reported", || {
        error = mic.take_error();
        error.is_some()
    });
    assert!(error.unwrap().to_string().contains("disconnected"));
    std::thread::sleep(Duration::from_millis(500));
    let quiet = heard
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|p| (0.1..0.4).contains(*p))
        .count();
    assert_eq!(quiet, 0, "nothing came from the other microphone");

    // the output goes: the same
    unplug("a");
    let mut error = None;
    wait_for("the lost output is reported", || {
        error = a_out.take_error();
        error.is_some()
    });
    assert!(error.unwrap().to_string().contains("disconnected"));
    assert!(b_out.take_error().is_none(), "the other one plays on");
}

#[test]
fn pulseaudio_does_not_replace_a_chosen_device() {
    let _one = alone();
    if !installed("pulseaudio") || !installed("pactl") {
        return;
    }
    let _server = pulseaudio();
    two_microphones();
    a_chosen_device_is_never_replaced();
}

/// A stream on the default output goes where the server puts it, and says where that is.
#[test]
fn a_stream_on_the_default_output_says_which_device_it_is_on() {
    let _one = alone();
    if !installed("pulseaudio") || !installed("pactl") {
        return;
    }
    let _server = pulseaudio();
    pactl(&["set-default-sink", "desk"]).unwrap();
    let b = LinuxBackend::new();
    b.list_devices().unwrap();
    let mut o = b.open_output(None, CFG, Box::new(Tone(0))).unwrap();
    o.start().unwrap();
    let on = |o: &dyn OutputStream, id: &str| {
        wait_for(id, || {
            b.list_devices().unwrap();
            o.device_id().as_deref() == Some(id)
        });
    };
    on(o.as_ref(), "pulse:desk");
    // somebody moves it in the system's sound settings although the default stays
    let input = pactl(&["list", "short", "sink-inputs"]).unwrap();
    let input = input.lines().next().unwrap().split('\t').next().unwrap();
    pactl(&["move-sink-input", input, "usb"]).unwrap();
    on(o.as_ref(), "pulse:usb");
    // that device goes: the server moves it on, without an error
    unplug("usb");
    on(o.as_ref(), "pulse:desk");
    assert!(o.take_error().is_none());
}

/// A server that hangs while a stream plays: closing the stream does not wait for it.
#[test]
fn closing_a_stream_on_a_hanging_server_is_quick() {
    let _one = alone();
    if !installed("pulseaudio") || !installed("pactl") {
        return;
    }
    let server = pulseaudio();
    let b = LinuxBackend::new();
    let mut o = b.open_output(None, CFG, Box::new(Tone(0))).unwrap();
    o.start().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let pid = server.children[0].id().to_string();
    Command::new("kill").args(["-STOP", &pid]).status().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let t = Instant::now();
    drop(o);
    let took = t.elapsed();
    Command::new("kill").args(["-CONT", &pid]).status().unwrap();
    assert!(took < Duration::from_millis(500), "{took:?}");
}

#[test]
fn a_server_that_hangs_costs_one_short_wait() {
    let _one = alone();
    if !installed("pulseaudio") || !installed("pactl") {
        return;
    }
    let server = pulseaudio();
    let mut m = Manager::new(Box::new(LinuxBackend::new()), Setup::default());
    assert_eq!(m.backend_name(), "pulseaudio");
    let pid = server.children[0].id().to_string();
    Command::new("kill").args(["-STOP", &pid]).status().unwrap();
    let t = Instant::now();
    m.poll();
    let first = t.elapsed();
    let t = Instant::now();
    m.poll();
    let second = t.elapsed();
    let during = offered(&m, Direction::Output);
    let refused = m
        .backend()
        .open_output(None, CFG, Box::new(Tone(0)))
        .map(|_| ());
    Command::new("kill").args(["-CONT", &pid]).status().unwrap();
    eprintln!("hanging server: first look {first:?}, second {second:?}");
    assert!(first < Duration::from_secs(2), "{first:?}");
    assert!(second < Duration::from_millis(500), "{second:?}");
    // while it hung, the devices were kept as they were and nothing was opened
    assert_eq!(during, ["Desk Speakers", "USB Interface"]);
    assert!(refused.unwrap_err().to_string().contains("does not answer"));
}

#[test]
fn pipewire_lists_plays_and_records_through_its_pulseaudio_side() {
    let _one = alone();
    let Some(_server) = pipewire() else {
        return;
    };
    let load = |class: &str, name: &str, text: &str| {
        pactl(&[
            "load-module",
            "module-null-sink",
            &format!("media.class={class}"),
            &format!("sink_name={name}"),
            &format!("sink_properties=device.description={text}"),
            "channel_map=front-left,front-right",
        ])
        .expect("a virtual device")
    };
    load("Audio/Sink", "desk", "Desk");
    load("Audio/Source/Virtual", "mic", "Mic");
    let mut m = Manager::new(Box::new(LinuxBackend::new()), Setup::default());
    assert_eq!(m.backend_name(), "pipewire");
    wait_for("the devices", || {
        m.refresh();
        offered(&m, Direction::Output).contains(&"Desk".to_string())
            && offered(&m, Direction::Input) == ["Mic"]
    });
    let desk = m
        .entries(Direction::Output)
        .iter()
        .find(|e| e.name == "Desk")
        .unwrap();
    assert_eq!(desk.kind, DeviceKind::Virtual);
    // the default is the server's, and a change of it is seen
    load("Audio/Sink", "second", "Second");
    for (name, text) in [("second", "Second"), ("desk", "Desk")] {
        wait_for("the sink", || pactl(&["set-default-sink", name]).is_some());
        wait_for("the new default", || {
            m.poll();
            m.default_entry(Direction::Output)
                .is_some_and(|e| e.name == text)
        });
    }
    let labels = offered(&m, Direction::Output);
    let mut once = labels.clone();
    once.sort();
    once.dedup();
    assert_eq!(once.len(), labels.len(), "nothing twice: {labels:?}");
    let b = LinuxBackend::new();
    let mut o = b
        .open_output(Some("pulse:desk"), CFG, Box::new(Tone(0)))
        .unwrap();
    o.start().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(o.take_error().is_none());
    assert!(o.latency_frames() > 0);
    let heard = Heard::default();
    let mut i = b
        .open_input(Some("pulse:mic"), CFG, Box::new(heard.clone()))
        .unwrap();
    i.start().unwrap();
    wait_for("input arrives", || heard.0 .0.load(Relaxed) >= 48000 / 10);
    assert!(i.take_error().is_none());
    drop(i);
    drop(o);
    two_microphones();
    wait_for("the microphones", || {
        let l = b.list_devices().and(b.list_inputs()).unwrap();
        l.iter().any(|d| d.id == "pulse:mic_a") && l.iter().any(|d| d.id == "pulse:mic_b")
    });
    a_chosen_device_is_never_replaced();
}

fn jackd(name: &str, rate: &str) -> Child {
    let driver = ["-d", "dummy", "-r", rate, "-p", "256", "-C", "2", "-P", "2"];
    spawn(
        Command::new("jackd")
            .args(["--no-realtime", "-n", name])
            .args(driver),
    )
}

/// A private jackd alone (no sound server), at 48000 Hz; `None` when it is not installed.
fn jack_alone(what: &str) -> Option<(Server, String)> {
    if !installed("jackd") {
        return None;
    }
    let d = dir(what);
    let name = format!("yamaar{}", std::process::id());
    std::env::set_var("JACK_DEFAULT_SERVER", &name);
    std::env::set_var("PULSE_SERVER", format!("unix:{}/none", d.display()));
    let server = Server {
        children: vec![jackd(&name, "48000")],
        dir: d,
    };
    Some((server, name))
}

/// A back-end that has a JACK client of its own (it asks for the devices).
fn with_client() -> LinuxBackend {
    let mut found = None;
    wait_for("jackd", || {
        // a new one each time: one that found no server looks again after seconds only
        let b = LinuxBackend::new();
        let ok = b.list_devices().is_ok() && b.name() == "jack";
        found = Some(b);
        ok
    });
    found.unwrap()
}

fn playing(b: &LinuxBackend) -> (Box<dyn OutputStream>, Arc<AtomicU64>) {
    struct Count(Arc<AtomicU64>);
    impl AudioCallback for Count {
        fn process(&mut self, out: &mut [f32], _: usize) {
            out.fill(0.25);
            self.0.fetch_add(1, Relaxed);
        }
    }
    let n = Arc::new(AtomicU64::new(0));
    let mut o = b
        .open_output(Some("jack:system"), CFG, Box::new(Count(n.clone())))
        .unwrap();
    o.start().unwrap();
    wait_for("JACK asks for audio", || n.load(Relaxed) > 3);
    (o, n)
}

/// Kills the server (`hard`: at once, as in a crash; else it is asked to end) and waits until the process is gone.
fn end(server: &mut Server, hard: bool) {
    let mut c = server.children.pop().unwrap();
    if hard {
        c.kill().unwrap();
    } else {
        let _ = Command::new("kill").arg(c.id().to_string()).status();
    }
    c.wait().unwrap();
}

/// Every client has its own thread that hears of the server's end. The first notice counts for all of them: no list shows the
/// lost server's devices after a stream said that it is gone.
#[test]
fn a_lost_jack_server_is_known_to_every_client_at_once() {
    let _one = alone();
    let Some((mut server, name)) = jack_alone("jack-all") else {
        return;
    };
    for round in 0..8 {
        let lists: Vec<LinuxBackend> = (0..6).map(|_| with_client()).collect();
        let (mut o, _) = playing(&lists[0]);
        end(&mut server, round % 2 == 0);
        let limit = Instant::now() + Duration::from_secs(15);
        while o.take_error().is_none() {
            assert!(Instant::now() < limit, "the loss is not reported");
            std::hint::spin_loop();
        }
        for (i, b) in lists.iter().enumerate() {
            let left = b.list_devices().unwrap_or_default();
            assert_ne!(b.name(), "jack", "round {round}, client {i}");
            assert!(!left.iter().any(|d| d.backend == "jack"));
        }
        assert!(o.start().is_err());
        server.children.push(jackd(&name, "48000"));
    }
    // ends with a server that runs, so that it is stopped properly
    with_client();
}

/// Only the device list is there, no stream that would report anything: it notices the end by itself, and the new server.
#[test]
fn the_device_list_follows_a_jack_server_that_ends_and_returns() {
    let _one = alone();
    let Some((mut server, name)) = jack_alone("jack-list") else {
        return;
    };
    let mut m = Manager::new(Box::new(with_client()), Setup::default());
    for hard in [true, false] {
        assert_eq!(offered(&m, Direction::Output).last().unwrap(), "system");
        end(&mut server, hard);
        wait_for("the list is without the lost server", || {
            m.poll();
            m.backend_name() != "jack"
        });
        for d in [Direction::Output, Direction::Input] {
            assert!(!offered(&m, d).contains(&"system".to_string()), "{hard}");
        }
        server.children.push(jackd(&name, "48000"));
        wait_for("the new server is listed", || {
            m.poll();
            m.backend_name() == "jack"
        });
    }
}

/// Clients are closed in every order at every moment around the server's end: before any notice, after some, while others look for
/// a server (which makes libjack delete the lost server's clients). This crashed inside `jack_client_close`.
#[test]
fn jack_clients_may_be_closed_at_any_moment_of_a_servers_end() {
    let _one = alone();
    let Some((mut server, name)) = jack_alone("jack-close") else {
        return;
    };
    // three orders, each with a server that is killed (four pauses) and one that ends properly (jackd needs 5 s for that)
    for round in 0..15 {
        let (order, pause) = (round / 5, round % 5);
        let mut b: Vec<LinuxBackend> = (0..4).map(|_| with_client()).collect();
        let (o, _) = playing(&b[0]);
        let mut i = b[1]
            .open_input(Some("jack:system"), CFG, Box::new(Heard::default()))
            .unwrap();
        i.start().unwrap();
        end(&mut server, pause < 4);
        std::thread::sleep(Duration::from_micros([0, 100, 500, 2000, 0][pause]));
        match order {
            // the streams first
            0 => drop((o, i, b)),
            // somebody looks for a server first
            1 => {
                let _ = LinuxBackend::new().list_devices();
                drop((b, i, o));
            }
            // one goes, one looks again, the others follow
            _ => {
                drop(b.pop());
                let _ = b[0].list_devices();
                let _ = LinuxBackend::new().list_devices();
                let _ = b[1].list_devices();
                drop((i, b, o));
            }
        }
        server.children.push(jackd(&name, "48000"));
    }
    let b = with_client();
    let (mut o, _) = playing(&b);
    assert!(o.take_error().is_none());
}

/// What is left of a lost server is closed only after the next server is in use: that one's clients go on undisturbed.
#[test]
fn clients_of_a_lost_jack_server_do_not_disturb_the_next_one() {
    let _one = alone();
    let Some((mut server, name)) = jack_alone("jack-next") else {
        return;
    };
    for round in 0..6 {
        let old = with_client();
        let (mut lost, _) = playing(&old);
        end(&mut server, round % 2 == 0);
        server.children.push(jackd(&name, "48000"));
        let new = with_client();
        let (mut o, n) = playing(&new);
        assert!(lost.take_error().is_some() && lost.take_error().is_none());
        drop(lost);
        drop(old);
        // one more client: libjack would delete all if it took the server for lost
        let more = with_client();
        let before = n.load(Relaxed);
        wait_for("the new stream goes on", || n.load(Relaxed) > before + 10);
        assert!(o.take_error().is_none(), "round {round}");
        assert_eq!((new.name(), more.name()), ("jack", "jack"));
    }
}

#[test]
fn jack_lists_plays_and_records_at_the_servers_rate_and_buffer() {
    let _one = alone();
    if !installed("jackd") {
        return;
    }
    let d = dir("jack");
    let name = format!("yamaar{}", std::process::id());
    std::env::set_var("JACK_DEFAULT_SERVER", &name);
    // no sound server: JACK is what there is
    std::env::set_var("PULSE_SERVER", format!("unix:{}/none", d.display()));
    let start = || jackd(&name, "44100");
    let mut server = Server {
        children: vec![start()],
        dir: d,
    };
    let mut m = None;
    wait_for("jackd", || {
        let x = Manager::new(Box::new(LinuxBackend::new()), Setup::default());
        let ok = x.backend_name() == "jack";
        m = Some(x);
        ok
    });
    let mut m = m.unwrap();
    assert_eq!(offered(&m, Direction::Output).last().unwrap(), "system");
    assert_eq!(offered(&m, Direction::Input).last().unwrap(), "system");
    // one rate and one buffer size for everybody: the defaults give way, and it is said
    let r = m.resolve();
    assert_eq!((r.sample_rate, r.buffer), (44100, 256));
    assert!(r.note.unwrap().contains("48000"));
    assert!(m.choose(Choice::Rate(48000)).is_err());

    let b = LinuxBackend::new();
    let cfg = StreamConfig {
        sample_rate: 44100,
        ..CFG
    };
    assert!(matches!(
        b.open_output(None, CFG, Box::new(Tone(0))),
        Err(AudioError::InvalidConfig(_))
    ));
    let played = Arc::new(AtomicU64::new(0));
    struct Count(Arc<AtomicU64>);
    impl AudioCallback for Count {
        fn process(&mut self, out: &mut [f32], ch: usize) {
            assert_eq!((out.len(), ch), (512, 2));
            out.fill(0.25);
            self.0.fetch_add(1, Relaxed);
        }
    }
    let mut o = b
        .open_output(Some("jack:system"), cfg, Box::new(Count(played.clone())))
        .unwrap();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(played.load(Relaxed), 0, "silent until started");
    o.start().unwrap();
    wait_for("JACK asks for audio", || played.load(Relaxed) > 20);
    let heard = Heard::default();
    let mut i = b
        .open_input(Some("jack:system"), cfg, Box::new(heard.clone()))
        .unwrap();
    i.start().unwrap();
    wait_for("JACK gives input", || heard.0 .0.load(Relaxed) > 4096);
    assert!(o.take_error().is_none() && i.take_error().is_none());
    drop(i);
    let mut first = server.children.pop().unwrap();
    first.kill().unwrap();
    first.wait().unwrap();
    wait_for("the lost server is reported", || o.take_error().is_some());
    assert!(o.take_error().is_none(), "once");
    drop(o);
    // `m` has a JACK client of its own, whose notice may still be on its way: what one client learned, all know
    m.poll();
    assert_ne!(m.backend_name(), "jack");
    drop(b);
    // a new server is found again
    server.children.push(start());
    wait_for("the new server", || {
        m.poll();
        m.backend_name() == "jack"
    });
    let mut o = LinuxBackend::new()
        .open_output(None, cfg, Box::new(Tone(0)))
        .unwrap();
    o.start().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(o.take_error().is_none());
}

/// Two services at once: both are listed, the sound server has the default, and JACK's device opens as well.
#[test]
fn a_sound_server_and_jack_side_by_side() {
    let _one = alone();
    if !["pulseaudio", "pactl", "jackd"]
        .iter()
        .all(|p| installed(p))
    {
        return;
    }
    let mut server = pulseaudio();
    let name = format!("yamaar{}", std::process::id());
    std::env::set_var("JACK_DEFAULT_SERVER", &name);
    server.children.push(jackd(&name, "48000"));
    let mut m = None;
    wait_for("both", || {
        let x = Manager::new(Box::new(LinuxBackend::new()), Setup::default());
        let ok = offered(&x, Direction::Output).contains(&"system".to_string());
        m = Some(x);
        ok
    });
    let m = m.unwrap();
    assert_eq!(m.backend_name(), "pulseaudio");
    assert_eq!(
        offered(&m, Direction::Output),
        ["Desk Speakers", "USB Interface", "system"]
    );
    assert_eq!(offered(&m, Direction::Input), ["Desk Mic", "system"]);
    assert_eq!(
        m.entries(Direction::Output)
            .iter()
            .filter(|e| e.is_default)
            .count(),
        1
    );
    for id in [None, Some("jack:system"), Some("pulse:usb")] {
        let mut o = m.backend().open_output(id, CFG, Box::new(Tone(0))).unwrap();
        o.start().unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(o.take_error().is_none(), "{id:?}");
    }
}

/// No service at all: what is left is ALSA, whose list on every computer holds converters, bridges and `null`. None of them is
/// offered; what is offered belongs to a sound card or was set up by somebody.
#[test]
fn alsas_converters_and_null_are_never_offered() {
    let _one = alone();
    let d = dir("alsa");
    std::env::set_var("PULSE_SERVER", format!("unix:{}/none", d.display()));
    std::env::set_var("JACK_DEFAULT_SERVER", "yamaar-none");
    let _server = Server {
        children: vec![],
        dir: d,
    };
    let m = Manager::new(Box::new(LinuxBackend::new()), Setup::default());
    if m.list_error.is_some() {
        eprintln!("skipped: ALSA is not installed");
        return;
    }
    let hidden: Vec<&str> = m
        .entries(Direction::Output)
        .iter()
        .filter(|e| !e.offered)
        .map(|e| e.id.as_str())
        .collect();
    eprintln!("not offered: {hidden:?}");
    assert!(hidden.contains(&"null"));
    let cards = std::fs::read_to_string("/proc/asound/cards").unwrap_or_default();
    for d in [Direction::Output, Direction::Input] {
        for e in m.entries(d).iter().filter(|e| e.offered) {
            assert!(
                e.id.contains("CARD=")
                    || e.id.starts_with("alsa-usb:")
                    || e.kind == DeviceKind::Virtual,
                "{e:?}"
            );
        }
        if cards.trim().is_empty() || cards.contains("no soundcards") {
            assert!(offered(&m, d).is_empty(), "no card, no device");
        }
    }
}
