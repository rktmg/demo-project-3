//! Private sound servers for tests: PulseAudio, PipeWire (and the helpers for jackd) with virtual devices, in their own
//! directory, stopped and removed when `Server` is dropped. Used by the tests of two crates.
#![allow(dead_code)]

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The servers are found through environment variables, which belong to the whole process: one test at a time.
pub fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Server {
    pub children: Vec<Child>,
    pub dir: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        for c in self.children.iter_mut().rev() {
            let _ = Command::new("kill").arg(c.id().to_string()).status();
            let end = Instant::now() + Duration::from_secs(3);
            while matches!(c.try_wait(), Ok(None)) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = c.kill();
            let _ = c.wait();
        }
        for k in [
            "PULSE_SERVER",
            "PULSE_COOKIE",
            "XDG_RUNTIME_DIR",
            "JACK_DEFAULT_SERVER",
        ] {
            std::env::remove_var(k);
        }
        // semaphores of a jackd that was killed
        let ours = format!("_yamaar{}_", std::process::id());
        for f in std::fs::read_dir("/dev/shm")
            .into_iter()
            .flatten()
            .flatten()
        {
            if f.file_name().to_string_lossy().contains(&ours) {
                let _ = std::fs::remove_file(f.path());
            }
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn installed(program: &str) -> bool {
    let found = std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()));
    if !found {
        eprintln!("skipped: {program} is not installed");
    }
    found
}

pub fn dir(name: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let d = std::env::temp_dir().join(format!("yamaar-snd-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700)).unwrap();
    d
}

pub fn spawn(c: &mut Command) -> Child {
    c.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the server starts")
}

pub fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(15);
    while !f() {
        assert!(Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub const SINK_A: &str =
    "sink_name=desk sink_properties=\"device.description='Desk Speakers'\" rate=48000 channels=2";
pub const SINK_B: &str =
    "sink_name=usb sink_properties=\"device.description='USB Interface'\" rate=48000 channels=2";

pub fn pulseaudio() -> Server {
    let d = dir("pa");
    std::env::set_var("XDG_RUNTIME_DIR", &d);
    std::env::set_var("PULSE_SERVER", format!("unix:{}/sock", d.display()));
    std::env::set_var("PULSE_COOKIE", d.join("cookie"));
    let c = spawn(
        Command::new("pulseaudio")
            .args(["-n", "--daemonize=no", "--exit-idle-time=-1", "--use-pid-file=no"])
            .args(["--disable-shm=yes", "-L"])
            .arg(format!(
                "module-native-protocol-unix auth-anonymous=1 socket={}/sock",
                d.display()
            ))
            .arg("-L")
            .arg(format!("module-null-sink {SINK_A}"))
            .arg("-L")
            .arg(format!("module-null-sink {SINK_B}"))
            .arg("-L")
            .arg("module-remap-source source_name=mic master=desk.monitor source_properties=\"device.description='Desk Mic'\"")
            .env("HOME", &d),
    );
    let s = Server {
        children: vec![c],
        dir: d,
    };
    wait_for("PulseAudio", || pactl(&["info"]).is_some());
    s
}

pub fn pactl(args: &[&str]) -> Option<String> {
    let o = Command::new("pactl").args(args).output().ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// The module that made the device `name` is unloaded: the device is unplugged.
pub fn unplug(name: &str) {
    let modules = pactl(&["list", "short", "modules"]).unwrap();
    let id = modules
        .lines()
        .find(|l| l.contains(&format!("_name={name}")))
        .and_then(|l| l.split('\t').next())
        .expect("the module is loaded")
        .to_string();
    pactl(&["unload-module", &id]).unwrap();
}

/// PipeWire with its PulseAudio side and WirePlumber; `None` (with a message) when something is not installed.
pub fn pipewire() -> Option<Server> {
    if ![
        "pipewire",
        "pipewire-pulse",
        "wireplumber",
        "dbus-daemon",
        "pactl",
    ]
    .iter()
    .all(|p| installed(p))
    {
        return None;
    }
    let d = dir("pw");
    std::env::set_var("XDG_RUNTIME_DIR", &d);
    std::env::set_var("PULSE_SERVER", format!("unix:{}/pulse/native", d.display()));
    // a message bus of its own, with no services that could be started through it
    let bus = format!("unix:path={}/bus", d.display());
    std::fs::write(
        d.join("bus.conf"),
        format!(
            "<busconfig><type>session</type><listen>{bus}</listen><policy context=\"default\">\
             <allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/>\
             <allow own=\"*\"/></policy></busconfig>"
        ),
    )
    .unwrap();
    let start = |p: &str| {
        spawn(
            Command::new(p)
                .env("HOME", &d)
                .env("DBUS_SESSION_BUS_ADDRESS", &bus),
        )
    };
    let mut s = Server {
        children: vec![spawn(
            Command::new("dbus-daemon")
                .arg(format!("--config-file={}/bus.conf", d.display()))
                .arg("--nofork"),
        )],
        dir: d.clone(),
    };
    // its Bluetooth part ends the whole program where there is no systemd-logind (a container)
    let conf = d.join(".config/wireplumber/bluetooth.lua.d");
    std::fs::create_dir_all(&conf).unwrap();
    std::fs::write(conf.join("51-off.lua"), "bluez_monitor.enabled = false\n").unwrap();
    wait_for("dbus", || d.join("bus").exists());
    s.children.push(start("pipewire"));
    wait_for("pipewire", || d.join("pipewire-0").exists());
    s.children.push(start("wireplumber"));
    s.children.push(start("pipewire-pulse"));
    wait_for("pipewire-pulse", || pactl(&["info"]).is_some());
    Some(s)
}

/// Two more outputs `a` and `b`, and a microphone that hears each one (`mic_a`, `mic_b`). `b` and `mic_b` become the defaults:
/// that is where a server moves the streams of a device that goes.
pub fn two_microphones() {
    for n in ["a", "b"] {
        pactl(&[
            "load-module",
            "module-null-sink",
            &format!("sink_name={n}"),
            "channel_map=front-left,front-right",
        ])
        .unwrap();
        wait_for("its monitor", || {
            pactl(&[
                "load-module",
                "module-remap-source",
                &format!("source_name=mic_{n}"),
                &format!("master={n}.monitor"),
            ])
            .is_some()
        });
    }
    wait_for("the defaults", || {
        pactl(&["set-default-source", "mic_b"]).is_some()
            && pactl(&["set-default-sink", "b"]).is_some()
    });
}
