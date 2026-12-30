//! CP09f audio mode: one worker process = one plug-in instance, driven through the shared-memory link of `yamaar-shm`.
//! The worker never blocks the application: it only reads published chunks and writes results. If the application dies the
//! worker notices (parent pid change) and exits; if the worker dies the application notices (heartbeat / child status).
//! Crash isolation, NOT a security sandbox.
//!
//! * The build identity the application wrote into the link is checked before the plug-in's module is touched.
//! * A command is answered after every block that was sent before it, so a saved state holds every value that travelled with
//!   them; opening an editor does not hold up the audio.
//! * On Windows and macOS control work is done by the process's main thread and the loop below runs beside it (`control.rs`).
//! * `offline`: the same loop for a render. The plug-in is told so (`kOffline`), and the application waits for each block.
use crate::control::{serve_main, Control, Plugin, SPLIT};
use crate::sys;
use std::path::Path;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::time::{Duration, Instant};
use yamaar_plugin_host::hosted::{self, Block, Layout, ParamHandle, ProcessSettings, Transport};
use yamaar_plugin_host::midi::{MidiEvent, MidiKind};
use yamaar_plugin_host::state::PluginState;
use yamaar_plugin_host::vst3::abi::Tuid;
use yamaar_plugin_sandbox::build_id::{mismatch, WORKER_BUILD_ID};
use yamaar_shm::link::*;

pub fn parse_uid(hex: &str) -> Option<Tuid> {
    if hex.len() != 32 || !hex.is_ascii() {
        return None;
    }
    let mut id = [0u8; 16];
    for (i, b) in id.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(id)
}

/// A value the application put into the blob.
fn f64_in(blob: &[u8]) -> Option<f64> {
    let b: [u8; 8] = blob.get(..8)?.try_into().ok()?;
    Some(f64::from_bits(u64::from_le_bytes(b)))
}

fn fail(link: &Link, text: &str) -> i32 {
    link.write_blob(text.as_bytes());
    link.word(W_STATE).store(STATE_FAILED, Release);
    1
}

/// Ends the worker when the application is gone, and when it asked for an end the main loop does not get to (a plug-in that
/// hangs): with everything the plug-in started, which is in the worker's process group.
fn watch(shm: &str) {
    let parent = sys::Parent::now();
    let link = Link::open(Path::new(shm)).ok();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(50));
        if parent.is_gone() {
            sys::kill_group_and_exit(6);
        }
        if link
            .as_ref()
            .is_some_and(|l| l.word(W_STOP).load(Acquire) != 0)
        {
            // the main loop sees the flag within a few milliseconds and closes the plug-in properly
            std::thread::sleep(Duration::from_millis(150));
            sys::kill_group_and_exit(0);
        }
    });
}

/// Values the plug-in changed that the application has not been told yet, newest of each parameter. Nothing is lost when the
/// ring to the application is full: they wait here.
#[derive(Default)]
struct Edits(Vec<(u32, f64)>);

impl Edits {
    fn publish(&mut self, handle: &ParamHandle, link: &Link) {
        handle.poll_plugin_edits(|id, v| match self.0.iter_mut().find(|e| e.0 == id) {
            Some(e) => e.1 = v,
            None => self.0.push((id, v)),
        });
        let n = self.0.len().min(link.edit_room());
        for (id, v) in self.0.drain(..n) {
            link.push_edit(id, v);
        }
        let flags = handle.take_restart_flags();
        if flags != 0 {
            link.word(W_RESTART).fetch_or(flags, Release);
        }
    }
}

/// A block that arrived this recently means audio is flowing.
const FLOWING: Duration = Duration::from_millis(60);
/// Commands that need the plug-in's own thread, see [`Control::reach`].
fn needs_the_plugin(cmd: u32) -> bool {
    matches!(
        cmd,
        CMD_SAVE_STATE
            | CMD_LOAD_STATE
            | CMD_STATE_COMMIT
            | CMD_RESET
            | CMD_REFRESH_LATENCY
            | CMD_EDITOR_OPEN
            | CMD_GET_PARAM
            | CMD_SET_PARAM
            | CMD_VALUE_STRING
    )
}
/// A command that could not begin for this long is answered with [`BUSY`]. Always shorter than the application's time limit for
/// it, after which it would end the worker: a person who chooses a file in the plug-in's window has done nothing wrong. Longer
/// where giving up costs something; a window alone can take seconds to close (two under Wine without a window manager).
fn patience(cmd: u32) -> Duration {
    Duration::from_secs(match cmd {
        CMD_LOAD_STATE | CMD_STATE_COMMIT | CMD_EDITOR_OPEN => 10,
        CMD_SAVE_STATE => 4, // the application waits, and has the settings it read last
        _ => 1,
    })
}
const BUSY: &str = "the plug-in is busy (is a dialog of its own open?)";
/// Longest time a save waits for a flowing block to carry the last parameter values.
const SAVE_WAIT: Duration = Duration::from_millis(150);

pub fn run(args: &[String]) -> i32 {
    let (Some([shm, bundle, uid, rate]), flags) = (args.get(..4), args.get(4..).unwrap_or(&[]))
    else {
        eprintln!(
            "usage: yamaar-plugin-worker audio <shm> <bundle> <class id> <rate> [key] [offline] [split]"
        );
        return 2;
    };
    let flag = |name: &str| flags.iter().any(|f| f == name);
    let (sidechain, offline) = (flag("key"), flag("offline"));
    let link = match Link::open(Path::new(shm)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("yamaar-plugin-worker audio: {e}");
            return 2;
        }
    };
    link.word(W_PID).store(std::process::id(), Relaxed);
    link.set_build(W_WORKER_BUILD, WORKER_BUILD_ID);
    if link.build(W_HOST_BUILD) != WORKER_BUILD_ID {
        return fail(&link, &mismatch(WORKER_BUILD_ID));
    }
    watch(shm);
    let (Some(cid), Ok(rate)) = (parse_uid(uid), rate.parse::<f64>()) else {
        return fail(&link, "bad class id or sample rate");
    };
    sys::prepare_main_thread();
    let mut inst = match hosted::open(Path::new(bundle), &cid) {
        Ok(i) => i,
        Err(e) => return fail(&link, &e),
    };
    let cfg = link.config();
    inst.set_sidechain(sidechain);
    let layout = match inst.prepare(&ProcessSettings {
        sample_rate: rate,
        max_block: cfg.max_frames,
        offline,
    }) {
        Ok(l) => l,
        Err(e) => return fail(&link, &format!("cannot prepare the plug-in: {e}")),
    };
    let list: Vec<String> = inst.parameters().iter().map(|p| p.encode_line()).collect();
    if !link.write_blob(list.join("\n").as_bytes()) {
        return fail(&link, "the parameter list does not fit the shared memory");
    }
    let plugin = Plugin::new(inst);
    if SPLIT || flag("split") {
        let (control, jobs, is_open) = Control::split();
        let audio = std::thread::Builder::new()
            .name("yamaar-plugin-audio".into())
            .spawn(move || {
                sys::prepare_audio_thread();
                drive(&link, plugin, layout, control, offline)
            });
        if audio.is_ok() {
            serve_main(&jobs, &is_open);
        }
    } else {
        drive(&link, plugin, layout, Control::here(), offline);
    }
    // whatever the plug-in started ends with the worker
    sys::kill_group_and_exit(0)
}

/// Tells the plug-in's own side the values it was too busy for. The sound has them already.
fn tell_late(control: &Control, inst: &mut Plugin, late: &mut Vec<(u32, f64)>) {
    if !late.is_empty() {
        let values = std::mem::take(late);
        control.call(inst, move |i| {
            for (id, v) in values {
                let _ = i.set_normalized(id, v); // refused: as when it is told at once
            }
        });
    }
}

/// The loop: blocks as they come, control commands between them. Ends when the application says so.
fn drive(link: &Link, mut inst: Plugin, layout: Layout, mut control: Control, offline: bool) {
    let cfg = link.config();
    let mut editor = false;
    let handle = inst.param_handle();
    let n = cfg.max_frames as usize;
    let (mut l, mut r) = (vec![0f32; n], vec![0f32; n]);
    let (mut in_l, mut in_r) = (vec![0f32; n], vec![0f32; n]);
    let mut events: Vec<MidiEvent> = Vec::with_capacity(cfg.max_events as usize + 1);
    let mut out_words: Vec<[u32; 4]> = Vec::with_capacity(OUT_EVENT_CAP + 64);
    let mut release_pending = false;
    link.word(W_LATENCY).store(layout.latency, Relaxed);
    link.word(W_KEY_CHANNELS)
        .store(layout.key_channels, Relaxed);
    link.word(W_KEY_CAPABLE)
        .store(u32::from(layout.key_capable), Relaxed);
    link.word(W_TAIL).store(inst.tail_samples(), Relaxed);
    let (mut key_l, mut key_r) = (vec![0f32; n], vec![0f32; n]);
    link.word(W_STATE).store(STATE_READY, Release);
    let mut done = link.word(W_DONE).load(Acquire);
    let mut beat = 0u64;
    // a state larger than the blob: what is waiting to be fetched in chunks / what has arrived so far (CP09p)
    let mut saved: Vec<u8> = Vec::new();
    let mut incoming: Vec<u8> = Vec::new();
    let mut edits = Edits::default();
    // the command being looked at: its number, the block it comes after, when it was first seen
    let mut command: Option<(u32, u32, Instant)> = None;
    let mut last_block: Option<Instant> = None;
    // values the plug-in's window has not been told because it was busy, and when to try again
    let mut late: Vec<(u32, f64)> = Vec::new();
    let mut try_late = Instant::now();
    loop {
        // read BEFORE looking for work: if the bell rings after this, the wait below returns at once
        let bell = link.word(W_BELL).load(Acquire);
        beat += 1;
        link.worker_beat().store(beat, Release);
        if link.word(W_STOP).load(Acquire) != 0 {
            link.word(W_STATE).store(STATE_EXITED, Release);
            break;
        }
        if editor && !control.is_open() {
            editor = false; // the user closed the window
            control.close();
            link.word(W_EDITOR).store(0, Release);
        }
        // what the plug-in's editor changed reaches the application also while nothing is processed
        edits.publish(&handle, link);
        // control commands, each after the blocks that were sent before it
        let seq = link.word(W_CMD_SEQ).load(Acquire);
        let mut due = false;
        if seq != link.word(W_ACK_SEQ).load(Relaxed) {
            let (_, after, seen) = match command {
                Some(c) if c.0 == seq => c,
                _ => *command.insert((seq, link.word(W_HEAD).load(Acquire), Instant::now())),
            };
            due = after.wrapping_sub(done) as i32 <= 0;
            // A value the plug-in has not taken yet belongs in the saved state. While blocks are flowing the next one takes it;
            // `save_state` would have to run a silent frame for it, which must not get into a sound that is playing.
            if due
                && link.word(W_CMD).load(Relaxed) == CMD_SAVE_STATE
                && handle.has_pending()
                && last_block.is_some_and(|t| t.elapsed() < FLOWING)
                && seen.elapsed() < SAVE_WAIT
            {
                due = false;
            }
        }
        let mut busy = false;
        if due {
            let cmd = link.word(W_CMD).load(Relaxed);
            if needs_the_plugin(cmd) && !control.is_opening() {
                if control.reach() {
                    tell_late(&control, &mut inst, &mut late);
                } else {
                    busy = command.is_some_and(|(_, _, seen)| seen.elapsed() > patience(cmd));
                    due = busy;
                }
            }
        } else if !late.is_empty() && !control.is_opening() && Instant::now() >= try_late {
            if control.reach() {
                tell_late(&control, &mut inst, &mut late);
            }
            try_late = Instant::now() + Duration::from_millis(50);
        }
        if busy {
            control.give_up();
            if link.word(W_CMD).load(Relaxed) == CMD_SET_PARAM {
                // the sound follows at once; the plug-in's window when it can
                if let Some(v) = f64_in(&link.read_blob()) {
                    let id = link.word(W_CMD_ARG).load(Relaxed);
                    handle.set_normalized(id, v);
                    late.retain(|e| e.0 != id);
                    late.push((id, v));
                }
            }
            link.write_blob(BUSY.as_bytes());
            command = None;
            link.word(W_RESULT).store(1, Relaxed);
            link.word(W_ACK_SEQ).store(seq, Release);
            link.wake_word(W_ACK_SEQ);
        } else if due {
            let arg = link.word(W_CMD_ARG).load(Relaxed);
            let mut result = 0u32;
            let mut answered = true;
            match link.word(W_CMD).load(Relaxed) {
                CMD_SAVE_STATE => match control.call(&mut inst, |i| i.save_state()) {
                    Ok(s) => {
                        let bytes = s.to_bytes();
                        link.word(W_BLOB_TOTAL).store(bytes.len() as u32, Release);
                        if bytes.len() <= BLOB_BYTES {
                            link.write_blob(&bytes);
                            saved.clear();
                        } else if bytes.len() <= MAX_STATE_BYTES {
                            link.write_blob(&bytes[..BLOB_BYTES]);
                            saved = bytes;
                        } else {
                            link.write_blob(b"the state is too large to transfer");
                            result = 1;
                        }
                    }
                    Err(e) => {
                        link.write_blob(e.as_bytes());
                        result = 1;
                    }
                },
                CMD_STATE_CHUNK_GET => {
                    let off = arg as usize;
                    if off >= saved.len() {
                        link.write_blob(b"no such part of the saved state");
                        result = 1;
                    } else {
                        let end = (off + BLOB_BYTES).min(saved.len());
                        link.write_blob(&saved[off..end]);
                    }
                }
                CMD_STATE_CHUNK_PUT => {
                    let off = arg as usize;
                    let chunk = link.read_blob();
                    if off == 0 {
                        incoming.clear();
                    }
                    if off != incoming.len() || incoming.len() + chunk.len() > MAX_STATE_BYTES {
                        incoming.clear();
                        link.write_blob(b"the state parts arrived out of order");
                        result = 1;
                    } else {
                        incoming.extend_from_slice(&chunk);
                    }
                }
                CMD_STATE_COMMIT => {
                    let total = link.word(W_BLOB_TOTAL).load(Acquire) as usize;
                    let bytes = std::mem::take(&mut incoming);
                    let r = if bytes.len() != total {
                        Err(format!(
                            "the state is incomplete ({} of {total} bytes)",
                            bytes.len()
                        ))
                    } else {
                        PluginState::from_bytes(&bytes)
                            .map_err(|e| format!("{e:?}"))
                            .and_then(|s| control.call(&mut inst, move |i| i.load_state(&s)))
                    };
                    if let Err(e) = r {
                        link.write_blob(e.as_bytes());
                        result = 1;
                    }
                }
                CMD_LOAD_STATE => {
                    let r = PluginState::from_bytes(&link.read_blob())
                        .map_err(|e| format!("{e:?}"))
                        .and_then(|s| control.call(&mut inst, move |i| i.load_state(&s)));
                    if let Err(e) = r {
                        link.write_blob(e.as_bytes());
                        result = 1;
                    }
                }
                CMD_RESET => {
                    control.call(&mut inst, |i| i.stop_processing());
                    release_pending = true;
                }
                CMD_REFRESH_LATENCY => {
                    if let Some(v) = control.call(&mut inst, |i| i.refresh_latency()) {
                        link.word(W_LATENCY).store(v, Relaxed);
                    } else {
                        result = 1;
                    }
                }
                CMD_EDITOR_OPEN => {
                    // opened beside this thread: an editor may take seconds to appear, and the audio goes on meanwhile
                    if !control.is_opening() {
                        let title = String::from_utf8_lossy(&link.read_blob()).into_owned();
                        match control.call(&mut inst, |i| i.editor_source()) {
                            Some(source) => control.open(source, title),
                            None => {
                                link.write_blob(
                                    b"this plug-in has no edit controller, so no editor",
                                );
                                result = 1;
                            }
                        }
                    }
                    if result == 0 {
                        match control.opened() {
                            None => answered = false,
                            Some(Ok(())) => {
                                editor = true;
                                link.word(W_EDITOR).store(1, Release);
                            }
                            Some(Err(e)) => {
                                link.write_blob(e.as_bytes());
                                result = 1;
                            }
                        }
                    }
                }
                CMD_EDITOR_CLOSE => {
                    editor = false;
                    control.close();
                    link.word(W_EDITOR).store(0, Release);
                }
                CMD_GET_PARAM => match control.call(&mut inst, move |i| i.get_normalized(arg)) {
                    Some(v) => {
                        link.write_blob(&v.to_bits().to_le_bytes());
                    }
                    None => result = 1,
                },
                CMD_VALUE_STRING => {
                    let v = f64_in(&link.read_blob());
                    match v.and_then(|v| control.call(&mut inst, move |i| i.value_string(arg, v))) {
                        Some(t) if !t.trim().is_empty() => {
                            // the blob is 1 MiB: a text longer than that is cut (never the case for a 128 unit string)
                            link.write_blob(t.as_bytes());
                        }
                        _ => result = 1,
                    }
                }
                CMD_SET_PARAM => {
                    let v = f64_in(&link.read_blob());
                    match v.map(|v| {
                        (
                            v,
                            control.call(&mut inst, move |i| i.set_normalized(arg, v)),
                        )
                    }) {
                        Some((_, Ok(()))) => {}
                        Some((v, Err(e))) => {
                            // the controller refused it; the processor is still given what the user chose
                            handle.set_normalized(arg, v);
                            link.write_blob(e.as_bytes());
                            result = 1;
                        }
                        None => result = 1,
                    }
                }
                _ => result = 2,
            }
            if answered {
                command = None;
                link.word(W_TAIL).store(inst.tail_samples(), Relaxed);
                link.word(W_FLUSHES)
                    .store(inst.parameter_flushes() as u32, Relaxed);
                link.word(W_RESULT).store(result, Relaxed);
                link.word(W_ACK_SEQ).store(seq, Release);
                link.wake_word(W_ACK_SEQ); // the host sleeps on this word while it waits for the answer
            }
        }
        // audio
        let head = link.word(W_HEAD).load(Acquire);
        if head == done {
            // nothing to process: sleep until the host rings the bell. The wait is bounded (5 ms) so that the stop flag, the
            // editor window and the heartbeat are still looked at regularly; an idle worker does not poll.
            link.wait_bell(bell, Duration::from_millis(5));
            continue;
        }
        let (meta, ne, np) = link.read_meta(done);
        if meta.reset {
            inst.stop_processing();
            release_pending = true;
        }
        let frames = meta.frames as usize;
        link.read_audio(done, &mut l[..frames], &mut r[..frames]);
        in_l[..frames].copy_from_slice(&l[..frames]);
        in_r[..frames].copy_from_slice(&r[..frames]);
        for i in 0..np {
            let (id, off, v) = link.read_point(done, i);
            inst.queue_param_point(id, off, v);
        }
        events.clear();
        if release_pending {
            release_pending = false;
            events.push(MidiEvent {
                offset: 0,
                channel: 0,
                kind: MidiKind::AllNotesOff,
            });
        }
        for i in 0..ne {
            if let Some(e) = MidiEvent::from_words(link.read_event(done, i)) {
                events.push(e);
            }
        }
        let input: [&[f32]; 2] = [&in_l[..frames], &in_r[..frames]];
        let mut out: [&mut [f32]; 2] = [&mut l[..frames], &mut r[..frames]];
        let mut block = Block {
            input: &input,
            output: &mut out,
            transport: Transport {
                playing: meta.playing,
                tempo: meta.tempo,
                position_frames: meta.position,
                beat: meta.beat,
                numerator: meta.numerator,
                denominator: meta.denominator,
            },
        };
        let got_key = link.read_key(done, &mut key_l, &mut key_r);
        let key: [&[f32]; 2] = [&key_l[..got_key.min(frames)], &key_r[..got_key.min(frames)]];
        // a key shorter than the block (or none) is silence on the key bus, never stale samples
        let keys: &[&[f32]] = if got_key >= frames && frames > 0 {
            &key
        } else {
            &[]
        };
        let status = u32::from(inst.process_with_key(&mut block, &events, keys).is_err());
        link.write_audio(done, &l[..frames], &r[..frames]);
        out_words.clear();
        if status == 0 {
            out_words.extend(inst.output_events().iter().map(MidiEvent::to_words));
        }
        let kept = link.write_out_events(done, &out_words);
        if out_words.len() > kept {
            link.word(W_OUT_DROPPED)
                .fetch_add((out_words.len() - kept) as u32, Relaxed);
        }
        link.set_status(done, status);
        // counters / notifications for the application
        if inst.take_problem() {
            link.word(W_PROBLEMS).fetch_add(1, Relaxed);
        }
        let st = inst.take_event_stats();
        link.word(W_DROPPED).fetch_add(st.dropped_in, Relaxed);
        link.word(W_UNMAPPED).fetch_add(st.unmapped, Relaxed);
        link.word(W_TAIL).store(inst.tail_samples(), Relaxed);
        link.word(W_SOUNDING)
            .store(inst.sounding_notes() as u32, Relaxed);
        link.complete(done);
        done = done.wrapping_add(1);
        last_block = Some(Instant::now());
        if offline {
            link.wake_word(W_DONE); // a render waits for exactly this block
        }
    }
    control.finish(inst); // the plug-in is closed properly
}
