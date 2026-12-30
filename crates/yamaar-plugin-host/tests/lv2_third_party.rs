//! OPT-IN: installed LV2 plug-ins that this project did not write, straight through the host. Every plug-in gets a process of
//! its own (this test program again), so one that crashes says so and the rest go on. Not part of a normal run.
//!
//! ```text
//! YAMAAR_THIRD_PARTY_LV2=/usr/lib/lv2 cargo test -p yamaar-plugin-host --test lv2_third_party -- --ignored --nocapture
//! ```
#![cfg(target_os = "linux")]
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use yamaar_plugin_host::editor::OpenEditor;
use yamaar_plugin_host::hosted::*;
use yamaar_plugin_host::midi::MidiEvent;
use yamaar_plugin_host::scan::{find_bundles, scan_bundle};

/// What the host says about a plug-in it will not load because of its description.
const REFUSALS: &[&str] = &[
    "needs what this host does not have",
    "which are not supported",
    "has no audio output",
    "up to 2 of each",
    "description cannot be used",
];
const ONE: &str = "YAMAAR_LV2_ONE";

fn settings(offline: bool) -> ProcessSettings {
    ProcessSettings {
        sample_rate: 48_000.0,
        max_block: 512,
        offline,
    }
}

/// Everything for one class; a line about it.
fn story(bundle: &std::path::Path, n: usize) -> Result<String, String> {
    let d = scan_bundle(bundle)?.swap_remove(n);
    let id: [u8; 16] =
        std::array::from_fn(|k| u8::from_str_radix(&d.uid[2 * k..2 * k + 2], 16).unwrap());
    let mut i = open(bundle, &id)?;
    let l = i.prepare(&settings(false))?;
    let tone: Vec<f32> = (0..512).map(|k| (k as f32 * 0.05).sin() * 0.3).collect();
    let mut heard = 0.0f32;
    let mut blocks = |i: &mut dyn HostedInstance, count: i64, frames: usize| {
        for b in 0..count {
            let (mut a, mut c) = (vec![0.0f32; frames], vec![0.0f32; frames]);
            let ev = [MidiEvent::note_on(9, 0, 60, 100)];
            let mut blk = Block {
                input: &[&tone[..frames], &tone[..frames]],
                output: &mut [a.as_mut_slice(), c.as_mut_slice()],
                transport: Transport {
                    playing: true,
                    position_frames: b * frames as i64,
                    ..Transport::default()
                },
            };
            i.process_with_key(&mut blk, if b == 0 { &ev } else { &[] }, &[])
                .map_err(|e| format!("block {b}: {e:?}"))?;
            heard = a.iter().chain(&c).fold(heard, |m, x| m.max(x.abs()));
        }
        Ok::<(), String>(())
    };
    blocks(&mut *i, 40, 512)?;
    blocks(&mut *i, 3, 77)?;
    // a value set while nothing plays, saved, and read in a second instance
    let par = i
        .parameters()
        .iter()
        .find(|p| !p.read_only() && p.step_count == 0)
        .cloned();
    let want = par
        .as_ref()
        .map(|p| if p.default_normalized > 0.5 { 0.3 } else { 0.7 });
    if let (Some(p), Some(v)) = (&par, want) {
        for (at, x) in [(100, 0.1), (300, 0.9)] {
            i.queue_param_point(p.id, at, x);
        }
        blocks(&mut *i, 1, 512)?;
        i.set_normalized(p.id, v)?;
    }
    let s = i.save_state()?;
    let mut j = open(bundle, &id)?;
    j.load_state(&s)?;
    j.prepare(&settings(true))?;
    if let (Some(p), Some(v)) = (&par, want) {
        let got = j.get_normalized(p.id).unwrap_or(-1.0);
        if (got - v).abs() > 0.01 {
            return Err(format!("{} set to {v} came back as {got}", p.title));
        }
    }
    blocks(&mut *j, 10, 512)?;
    // its window, when there is a display to put it on
    let mut window = String::new();
    if let (Some(src), true) = (i.editor_source(), std::env::var_os("DISPLAY").is_some()) {
        window = match OpenEditor::open(&*src, "test") {
            Ok(mut e) => {
                let t = Instant::now();
                while t.elapsed() < Duration::from_millis(400) {
                    if !e.step(Duration::from_millis(10)) {
                        return Err("its window closed by itself".into());
                    }
                    blocks(&mut *i, 1, 512)?;
                }
                format!(" {:?}", e.info().1)
            }
            Err(e) => format!(" refused: {e}"),
        };
    }
    Ok(format!(
        "{}/{} ch{}{}, {} parameters, latency {}, state {} bytes, peak {heard:.3}, editor {}{window}",
        l.in_channels,
        l.out_channels,
        if l.key_capable { "+key" } else { "" },
        if l.takes_events { ", MIDI" } else { "" },
        i.parameters().len(),
        l.latency,
        s.component.len(),
        if i.editor_source().is_some() {
            "yes"
        } else {
            "no"
        },
    ))
}

#[test]
#[ignore = "runs installed LV2 plug-ins: set YAMAAR_THIRD_PARTY_LV2=<folder> and pass --ignored"]
fn installed_lv2_plugins() {
    if let Some(one) = std::env::var_os(ONE) {
        let one = one.into_string().unwrap();
        let (n, bundle) = one.split_once(' ').unwrap();
        match story(bundle.as_ref(), n.parse().unwrap()) {
            Ok(s) => println!("@ ok {s}"),
            Err(e) => println!("@ no {e}"),
        }
        return;
    }
    let root = PathBuf::from(
        std::env::var_os("YAMAAR_THIRD_PARTY_LV2").expect("YAMAAR_THIRD_PARTY_LV2 is not set"),
    );
    let (mut ok, mut refused, mut bad) = (0, 0, 0);
    for b in find_bundles(&root) {
        let list = match scan_bundle(&b) {
            Ok(v) => v,
            Err(e) => {
                println!("LIST  {}: {e}", b.display());
                continue;
            }
        };
        for (n, d) in list.iter().enumerate() {
            let mut c = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--nocapture",
                    "--exact",
                    "installed_lv2_plugins",
                ])
                .env(ONE, format!("{n} {}", b.display()))
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let t = Instant::now();
            let ended = loop {
                match c.try_wait().unwrap() {
                    Some(s) => break Some(s),
                    None if t.elapsed() > Duration::from_secs(60) => {
                        c.kill().unwrap();
                        break None;
                    }
                    None => std::thread::sleep(Duration::from_millis(5)),
                }
            };
            let out = c.wait_with_output().unwrap();
            let out = String::from_utf8_lossy(&out.stdout).into_owned();
            let line = out.lines().find_map(|l| l.split_once("@ ")).map(|x| x.1);
            let clean = ended.is_some_and(|s| s.success());
            let (what, text) = match line {
                Some(l) if l.starts_with("ok ") && clean => ("OK", l[3..].to_string()),
                Some(l) if REFUSALS.iter().any(|r| l.contains(r)) => {
                    ("REFUSED", l[3..].to_string())
                }
                Some(l) => ("BAD", format!("{} ({ended:?})", &l[3..])),
                None => ("BAD", format!("no answer ({ended:?})")),
            };
            match what {
                "OK" => ok += 1,
                "REFUSED" => refused += 1,
                _ => bad += 1,
            }
            println!("{what:<8} {}: {text}", d.name);
        }
    }
    println!("{ok} ok, {refused} refused, {bad} bad");
    assert!(ok > 0, "nothing was checked");
}
