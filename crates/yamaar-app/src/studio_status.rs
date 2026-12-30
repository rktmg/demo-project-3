//! The facts the Dashboard's Studio Status page shows that only the app layer can read: the audio output, the MIDI
//! ports, the process memory, the installed memory, the disk of the projects folder, the CPU and the operating system.
//! Each reader says what it cannot read ("not available") instead of inventing a value. The text builders are pure, so
//! their wording and order (the original's `DashboardPages`, Studio Status) are tested without a device. The only reads
//! are of `/proc`, `df` and the device lists the application already holds: nothing here touches the audio thread.

use std::path::Path;
use std::sync::OnceLock;
use yamaar_audio_io::LatencySource;

/// What the page writes where the original says "not available".
pub const NOT_AVAILABLE: &str = "not available";
/// The audio-processing CPU share. The original measures it on the audio thread; this build does not, so it says so.
pub const CPU_NOT_MEASURED: &str = "not measured in this build";

/// `key:   <number> kB` from a `/proc` style file (the number in kibibytes).
pub fn parse_kib(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let rest = line.strip_prefix(key)?.trim_start().strip_prefix(':')?;
        rest.split_whitespace().next()?.parse().ok()
    })
}

/// Disk space of the volume that holds a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiskUsage {
    /// Bytes available to the user.
    pub free: u64,
    /// Bytes on the volume.
    pub total: u64,
}

/// The data line of `df -Pk` (the 1024-byte blocks: total in column 2, available in column 4). `None` when the line is
/// missing, unreadable, or the volume reports no size.
pub fn parse_df(text: &str) -> Option<DiskUsage> {
    let line = text.lines().nth(1)?;
    let mut cols = line.split_whitespace();
    let total_k: u64 = cols.nth(1)?.parse().ok()?;
    let free_k: u64 = cols.nth(1)?.parse().ok()?;
    (total_k > 0).then_some(DiskUsage {
        free: free_k * 1024,
        total: total_k * 1024,
    })
}

/// A byte count as the Samples page writes sizes ("512 B", "2.0 KB", "3.5 MB", "1.20 GB").
pub fn human_bytes(bytes: u64) -> String {
    yamaar_ui::dashboard::size_text(bytes)
}

/// The resident memory of this process, from `/proc/self/status` (Linux only; `None` elsewhere).
pub fn process_memory_bytes() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/self/status").ok()?;
    parse_kib(&text, "VmRSS").map(|k| k * 1024)
}

/// The installed memory in whole megabytes, from `/proc/meminfo` (Linux only; `None` elsewhere).
pub fn installed_memory_mb() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    parse_kib(&text, "MemTotal").map(|k| k / 1024)
}

/// The disk of the volume that holds `dir`, from `df -Pk` or from Windows (`None` when they cannot tell).
pub fn disk_usage(dir: &Path) -> Option<DiskUsage> {
    if cfg!(windows) {
        let (free, total) = yamaar_audio_io::disk_space::free_and_total(dir)?;
        return (total > 0).then_some(DiskUsage { free, total });
    }
    let out = yamaar_core::process::quiet("df")
        .arg("-Pk")
        .arg(dir)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_df(&String::from_utf8_lossy(&out.stdout))
}

/// The model name from `/proc/cpuinfo` (the first "model name" line).
pub fn parse_cpu_model(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let rest = line
            .strip_prefix("model name")?
            .trim_start()
            .strip_prefix(':')?;
        let model = rest.trim();
        (!model.is_empty()).then(|| model.to_string())
    })
}

/// The CPU model of this machine, read once (Linux only; `None` elsewhere).
pub fn cpu_model() -> Option<&'static str> {
    static MODEL: OnceLock<Option<String>> = OnceLock::new();
    MODEL
        .get_or_init(|| {
            std::fs::read_to_string("/proc/cpuinfo")
                .ok()
                .and_then(|t| parse_cpu_model(&t))
        })
        .as_deref()
}

/// Latency in milliseconds of `frames` at `rate` Hz.
pub fn latency_ms(frames: u32, rate: u32) -> f64 {
    frames as f64 * 1000.0 / rate as f64
}

/// What Studio Status shows for the output latency. Only `Measured` is what the device itself reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LatencyReading {
    /// No stream is open, or the stream reports no figure.
    NotAvailable,
    /// A stream is open but has not produced a figure yet (its first period has not been written).
    Initializing,
    /// Frames read from the device while the stream runs.
    Measured(u32),
    /// Frames the backend computed from its buffer sizes, not asked of the device.
    Estimated(u32),
}

/// The reading for the output: whether a stream runs, and what that stream reports now (`None` when no stream exists).
/// A zero figure means "not known yet" and is never shown as a latency of zero.
pub fn latency_reading(running: bool, live: Option<(u32, LatencySource)>) -> LatencyReading {
    match (running, live) {
        (false, _) | (true, None) => LatencyReading::NotAvailable,
        (true, Some((0, _))) => LatencyReading::Initializing,
        (true, Some((frames, LatencySource::Measured))) => LatencyReading::Measured(frames),
        (true, Some((frames, LatencySource::Estimated))) => LatencyReading::Estimated(frames),
        (true, Some((_, LatencySource::Unknown))) => LatencyReading::NotAvailable,
    }
}

/// What the audio side knows: whether there is an engine, whether a stream runs, why the last one did not open, and,
/// while it runs, the device, its sample rate, buffer and output latency.
pub struct AudioFacts<'a> {
    pub engine: bool,
    pub running: bool,
    pub last_error: &'a str,
    /// (device name, device type) of the running stream.
    pub device: Option<(&'a str, &'a str)>,
    pub sample_rate: Option<u32>,
    pub buffer: Option<u32>,
    pub latency: LatencyReading,
}

/// The audio lines, in the original's order and wording.
pub fn audio_text(f: &AudioFacts) -> String {
    let status = if !f.engine {
        "no audio engine".to_string()
    } else if f.running {
        "running".to_string()
    } else if f.last_error.trim().is_empty() {
        "not running".to_string()
    } else {
        format!("not running: {}", f.last_error.trim())
    };
    let device = f.device.map_or_else(
        || "none open".to_string(),
        |(name, kind)| format!("{name} ({kind})"),
    );
    let rate = f
        .sample_rate
        .map_or_else(|| NOT_AVAILABLE.to_string(), |r| format!("{r} Hz"));
    let buffer = f
        .buffer
        .map_or_else(|| NOT_AVAILABLE.to_string(), |b| format!("{b} samples"));
    // a figure needs a rate to be given in milliseconds; without one it is not shown
    let in_ms = |frames: u32, note: &str| match f.sample_rate {
        Some(r) if r > 0 => format!("{:.1} ms ({note})", latency_ms(frames, r)),
        _ => NOT_AVAILABLE.to_string(),
    };
    let latency = match f.latency {
        LatencyReading::NotAvailable => NOT_AVAILABLE.to_string(),
        LatencyReading::Initializing => "initializing, no figure from the stream yet".to_string(),
        LatencyReading::Measured(frames) => in_ms(frames, "measured by the device"),
        LatencyReading::Estimated(frames) => in_ms(
            frames,
            "estimated from the buffer size, not reported by the device",
        ),
    };
    format!(
        "Audio device status:  {status}\nDevice:  {device}\nSample rate:  {rate}\nBuffer size:  {buffer}\nOutput latency:  {latency}\nCPU usage (audio processing):  {CPU_NOT_MEASURED}"
    )
}

/// One MIDI input: whether it is present, and whether it is switched on.
pub struct MidiInput<'a> {
    pub name: &'a str,
    pub present: bool,
    pub enabled: bool,
}

/// One MIDI output: whether it is present.
pub struct MidiOutput<'a> {
    pub name: &'a str,
    pub present: bool,
}

/// The MIDI lines: each input with "(enabled)", "(switched off)" or "(not connected)", each output with "(not
/// connected)" when it is missing, and any error the port listing gave.
pub fn midi_text(inputs: &[MidiInput], outputs: &[MidiOutput], list_error: Option<&str>) -> String {
    let count = |n: usize| {
        if n == 0 {
            "none found".to_string()
        } else {
            n.to_string()
        }
    };
    let mut s = format!("MIDI inputs:  {}", count(inputs.len()));
    for i in inputs {
        let state = if !i.present {
            "(not connected)"
        } else if i.enabled {
            "(enabled)"
        } else {
            "(switched off)"
        };
        s.push_str(&format!("\n    {}  {state}", i.name));
    }
    s.push_str(&format!("\nMIDI outputs:  {}", count(outputs.len())));
    for o in outputs {
        if o.present {
            s.push_str(&format!("\n    {}", o.name));
        } else {
            s.push_str(&format!("\n    {}  (not connected)", o.name));
        }
    }
    if let Some(e) = list_error {
        s.push_str(&format!("\nMIDI port listing:  {e}"));
    }
    s
}

/// What the system side knows, for the System card.
pub struct SystemFacts<'a> {
    pub process_memory: Option<u64>,
    pub installed_mb: Option<u64>,
    pub disk: Option<DiskUsage>,
    /// The folder the disk figure is for, and which kind of folder it is. `None` when neither is known.
    pub folder: Option<(&'a str, FolderSource)>,
    pub os: &'a str,
    pub cpu_model: Option<&'a str>,
    pub cores: usize,
}

/// Why the System card names a folder: the open project's, or the settings folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderSource {
    OpenProject,
    Settings,
}

/// The System lines, in the original's order and wording.
pub fn system_text(f: &SystemFacts) -> String {
    let memory = f
        .process_memory
        .map_or_else(|| "not available on this system".to_string(), human_bytes);
    let installed = f
        .installed_mb
        .map_or_else(|| NOT_AVAILABLE.to_string(), |m| format!("{m} MB"));
    let disk = match f.disk {
        Some(d) if d.total > 0 => {
            let used = (100.0 * (d.total - d.free.min(d.total)) as f64 / d.total as f64).round();
            format!(
                "{} free of {}  ({used:.0} % used)",
                human_bytes(d.free),
                human_bytes(d.total)
            )
        }
        _ => NOT_AVAILABLE.to_string(),
    };
    let cpu = f.cpu_model.map_or_else(
        || "not available on this system".to_string(),
        str::to_string,
    );
    let folder = match f.folder {
        Some((path, FolderSource::OpenProject)) => format!("Open project folder:  {path}"),
        Some((path, FolderSource::Settings)) => format!("Settings folder:  {path}"),
        None => format!("Folder:  {NOT_AVAILABLE}"),
    };
    format!(
        "Memory used by YamAarStudio:  {memory}\nInstalled memory:  {installed}\nDisk (folder below):  {disk}\n{folder}\nOperating system:  {}\nCPU:  {cpu} ({} cores)",
        f.os, f.cores
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_values_are_read_in_kibibytes() {
        let status = "Name:\tyamaar\nVmPeak:\t  900 kB\nVmRSS:\t   12345 kB\nThreads:\t4\n";
        assert_eq!(parse_kib(status, "VmRSS"), Some(12345));
        assert_eq!(parse_kib(status, "VmSwap"), None);
        assert_eq!(
            parse_kib("MemTotal:       16384000 kB\n", "MemTotal"),
            Some(16_384_000)
        );
    }

    #[test]
    fn df_reports_total_and_available_in_bytes() {
        let out = "Filesystem     1024-blocks      Used Available Capacity Mounted on\n/dev/sda1        1000000    400000    600000      40% /\n";
        let d = parse_df(out).unwrap();
        assert_eq!(d.total, 1_000_000 * 1024);
        assert_eq!(d.free, 600_000 * 1024);
        assert_eq!(parse_df("Filesystem\n"), None);
        assert_eq!(parse_df(""), None);
        assert_eq!(
            parse_df("H\n/dev/x 0 0 0 0 /\n"),
            None,
            "a volume with no size"
        );
    }

    #[test]
    fn the_cpu_model_is_read_from_the_model_name_line() {
        let info = "processor\t: 0\nvendor_id\t: GenuineIntel\nmodel name\t: Intel(R) Xeon(R) CPU @ 2.20GHz\ncpu MHz\t\t: 2200\n";
        assert_eq!(
            parse_cpu_model(info).as_deref(),
            Some("Intel(R) Xeon(R) CPU @ 2.20GHz")
        );
        assert_eq!(parse_cpu_model("processor : 0\n"), None);
        assert_eq!(
            parse_cpu_model("model name :   \n"),
            None,
            "an empty name is no name"
        );
    }

    #[test]
    fn sizes_read_as_the_samples_page_writes_them() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(2048), "2.0 KB");
        assert_eq!(human_bytes(3 * 1024 * 1024 + 512 * 1024), "3.5 MB");
        assert_eq!(human_bytes(5 * 1024 * 1024 * 1024), "5.00 GB");
    }

    #[test]
    fn latency_is_given_in_milliseconds() {
        assert!((latency_ms(512, 48_000) - 10.666).abs() < 0.001);
        assert_eq!(latency_ms(0, 44_100), 0.0);
    }

    fn audio(engine: bool, running: bool, err: &str) -> AudioFacts<'_> {
        AudioFacts {
            engine,
            running,
            last_error: err,
            device: None,
            sample_rate: None,
            buffer: None,
            latency: LatencyReading::NotAvailable,
        }
    }

    #[test]
    fn the_audio_status_says_running_not_running_with_the_error_or_no_engine() {
        let none = audio_text(&audio(false, false, ""));
        assert!(
            none.starts_with("Audio device status:  no audio engine\n"),
            "{none}"
        );
        assert!(
            audio_text(&audio(true, false, "")).starts_with("Audio device status:  not running\n")
        );
        let failed = audio_text(&audio(true, false, "  device busy  "));
        assert!(
            failed.starts_with("Audio device status:  not running: device busy\n"),
            "{failed}"
        );
        let ok = audio_text(&AudioFacts {
            device: Some(("Speakers", "ALSA")),
            sample_rate: Some(48_000),
            buffer: Some(256),
            latency: LatencyReading::Measured(512),
            ..audio(true, true, "")
        });
        assert!(ok.starts_with("Audio device status:  running\n"));
        assert!(ok.contains("Device:  Speakers (ALSA)"));
        assert!(ok.contains("Sample rate:  48000 Hz"));
        assert!(ok.contains("Buffer size:  256 samples"));
        assert!(
            ok.contains("Output latency:  10.7 ms (measured by the device)"),
            "{ok}"
        );
        assert!(ok.contains(&format!(
            "CPU usage (audio processing):  {CPU_NOT_MEASURED}"
        )));
    }

    #[test]
    fn a_zero_or_unknown_figure_is_never_shown_as_a_latency() {
        // a stream that has not written a period yet is initializing, not 0.0 ms
        assert_eq!(
            latency_reading(true, Some((0, LatencySource::Unknown))),
            LatencyReading::Initializing
        );
        assert_eq!(
            latency_reading(true, Some((0, LatencySource::Measured))),
            LatencyReading::Initializing
        );
        // a figure with no source is not shown as one
        assert_eq!(
            latency_reading(true, Some((512, LatencySource::Unknown))),
            LatencyReading::NotAvailable
        );
        // no open stream, or no stream at all: not available
        assert_eq!(
            latency_reading(false, Some((512, LatencySource::Measured))),
            LatencyReading::NotAvailable
        );
        assert_eq!(latency_reading(true, None), LatencyReading::NotAvailable);
    }

    #[test]
    fn measured_and_estimated_latency_are_worded_differently() {
        assert_eq!(
            latency_reading(true, Some((480, LatencySource::Measured))),
            LatencyReading::Measured(480)
        );
        assert_eq!(
            latency_reading(true, Some((480, LatencySource::Estimated))),
            LatencyReading::Estimated(480)
        );
        let est = audio_text(&AudioFacts {
            device: Some(("Speakers", "CoreAudio")),
            sample_rate: Some(48_000),
            buffer: Some(256),
            latency: LatencyReading::Estimated(512),
            ..audio(true, true, "")
        });
        assert!(
            est.contains("Output latency:  10.7 ms (estimated from the buffer size, not reported by the device)"),
            "{est}"
        );
        assert!(!est.contains("measured by the device"), "{est}");
        let init = audio_text(&AudioFacts {
            sample_rate: Some(48_000),
            latency: LatencyReading::Initializing,
            ..audio(true, true, "")
        });
        assert!(
            init.contains("Output latency:  initializing, no figure from the stream yet"),
            "{init}"
        );
    }

    #[test]
    fn a_stopped_engine_has_no_device_and_no_figures() {
        let s = audio_text(&audio(true, false, ""));
        assert!(s.contains("Device:  none open"));
        assert!(s.contains("Sample rate:  not available"));
        assert!(s.contains("Output latency:  not available"));
    }

    #[test]
    fn the_midi_lines_say_enabled_switched_off_or_not_connected() {
        let ins = [
            MidiInput {
                name: "Keys",
                present: true,
                enabled: true,
            },
            MidiInput {
                name: "Pad",
                present: true,
                enabled: false,
            },
            MidiInput {
                name: "Old",
                present: false,
                enabled: true,
            },
        ];
        let outs = [
            MidiOutput {
                name: "Synth",
                present: true,
            },
            MidiOutput {
                name: "Gone",
                present: false,
            },
        ];
        let s = midi_text(&ins, &outs, Some("listing failed"));
        assert!(s.starts_with("MIDI inputs:  3\n    Keys  (enabled)\n    Pad  (switched off)\n    Old  (not connected)"), "{s}");
        assert!(
            s.contains("\nMIDI outputs:  2\n    Synth\n    Gone  (not connected)"),
            "{s}"
        );
        assert!(s.ends_with("MIDI port listing:  listing failed"));
        let none = midi_text(&[], &[], None);
        assert_eq!(none, "MIDI inputs:  none found\nMIDI outputs:  none found");
    }

    #[test]
    fn the_disk_line_gives_free_total_and_the_percent_used() {
        let d = DiskUsage {
            free: 600 * 1024 * 1024 * 1024,
            total: 1000 * 1024 * 1024 * 1024,
        };
        let s = system_text(&SystemFacts {
            process_memory: None,
            installed_mb: None,
            disk: Some(d),
            folder: Some(("/projects", FolderSource::OpenProject)),
            os: "linux",
            cpu_model: None,
            cores: 4,
        });
        assert!(
            s.contains("Disk (folder below):  600.00 GB free of 1000.00 GB  (40 % used)"),
            "{s}"
        );
        let unknown = system_text(&SystemFacts {
            process_memory: None,
            installed_mb: None,
            disk: None,
            folder: Some(("/projects", FolderSource::Settings)),
            os: "linux",
            cpu_model: None,
            cores: 1,
        });
        assert!(unknown.contains("Disk (folder below):  not available"));
    }

    #[test]
    fn the_folder_line_names_the_open_project_the_settings_folder_or_nothing() {
        let base = |folder| SystemFacts {
            process_memory: None,
            installed_mb: None,
            disk: None,
            folder,
            os: "linux",
            cpu_model: None,
            cores: 1,
        };
        let open = system_text(&base(Some((
            "/home/me/projects",
            FolderSource::OpenProject,
        ))));
        assert!(
            open.contains("\nOpen project folder:  /home/me/projects\n"),
            "{open}"
        );
        assert!(!open.contains("Projects folder:"), "{open}");
        let settings = system_text(&base(Some((
            "/home/me/.config/YamAarStudio",
            FolderSource::Settings,
        ))));
        assert!(
            settings.contains("\nSettings folder:  /home/me/.config/YamAarStudio\n"),
            "{settings}"
        );
        let none = system_text(&base(None));
        assert!(none.contains("\nFolder:  not available\n"), "{none}");
        assert!(!none.contains("Projects folder"), "{none}");
    }

    #[test]
    fn the_system_lines_follow_the_original_order_and_wording() {
        let s = system_text(&SystemFacts {
            process_memory: Some(12 * 1024 * 1024),
            installed_mb: Some(16_384),
            disk: None,
            folder: Some(("/home/me/projects", FolderSource::OpenProject)),
            os: "linux",
            cpu_model: Some("Test CPU"),
            cores: 8,
        });
        let lines: Vec<&str> = s.lines().collect();
        assert_eq!(lines[0], "Memory used by YamAarStudio:  12.0 MB");
        assert_eq!(lines[1], "Installed memory:  16384 MB");
        assert!(lines[2].starts_with("Disk (folder below):  "));
        assert_eq!(lines[3], "Open project folder:  /home/me/projects");
        assert_eq!(lines[4], "Operating system:  linux");
        assert_eq!(lines[5], "CPU:  Test CPU (8 cores)");
        let unknown = system_text(&SystemFacts {
            process_memory: None,
            installed_mb: None,
            disk: None,
            folder: Some(("x", FolderSource::Settings)),
            os: "os",
            cpu_model: None,
            cores: 2,
        });
        assert!(unknown.contains("Memory used by YamAarStudio:  not available on this system"));
        assert!(unknown.contains("CPU:  not available on this system (2 cores)"));
    }
}
