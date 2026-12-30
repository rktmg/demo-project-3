//! The worker's requests: list a bundle's classes, validate one class. Runs in the worker only.
use crate::audio::parse_uid;
use std::path::Path;
use yamaar_plugin_host::hosted::{
    open_class, Block, OpenError, ProcessError, ProcessSettings, Transport,
};
use yamaar_plugin_host::midi::MidiEvent;
use yamaar_plugin_host::scan::scan_bundle;
use yamaar_plugin_sandbox::protocol::*;

pub fn handle(m: Message) -> Option<Message> {
    match m {
        Message::Ping => Some(Message::Pong),
        Message::Scan { path } => Some(scan(&path)),
        Message::Validate {
            path,
            uid,
            sample_rate,
            block,
        } => Some(validate(&path, &uid, sample_rate, block)),
        Message::Shutdown => None,
        _ => Some(Message::Error {
            code: ERR_BAD_REQUEST,
            text: "unexpected request".into(),
        }),
    }
}

fn err(code: u16, text: impl Into<String>) -> Message {
    let mut t: String = text.into();
    t.truncate(t.char_indices().nth(400).map_or(t.len(), |(i, _)| i));
    Message::Error { code, text: t }
}

fn small(c: &ClassRecord) -> bool {
    [&c.name, &c.vendor, &c.version, &c.sub_categories, &c.uid]
        .iter()
        .all(|s| s.len() <= MAX_STRING)
}

fn scan(path: &str) -> Message {
    let found = match scan_bundle(Path::new(path)) {
        Ok(v) => v,
        Err(e) => return err(ERR_LOAD_FAILED, e),
    };
    let mut classes = Vec::new();
    let (mut skipped, mut truncated) = (0u32, false);
    for d in found {
        let rec = ClassRecord {
            name: d.name,
            vendor: d.vendor,
            version: d.version,
            sub_categories: d.sub_categories,
            uid: d.uid,
            is_instrument: d.is_instrument,
        };
        if !small(&rec) {
            skipped += 1;
        } else if classes.len() >= MAX_CLASSES {
            truncated = true;
        } else {
            classes.push(rec);
        }
    }
    Message::ScanResult {
        classes,
        skipped,
        truncated,
    }
}

const BLOCKS: u32 = 8;

fn validate(path: &str, uid: &str, sample_rate: f64, block: u32) -> Message {
    let Some(cid) = parse_uid(uid) else {
        return err(ERR_BAD_REQUEST, "class id is not 32 hex digits");
    };
    if !(sample_rate.is_finite() && (8_000.0..=384_000.0).contains(&sample_rate))
        || !(1..=8192).contains(&block)
    {
        return err(ERR_BAD_REQUEST, "sample rate or block size out of range");
    }
    let opened = match open_class(Path::new(path), &cid) {
        Ok(o) => o,
        Err(OpenError::Load(e)) => return err(ERR_LOAD_FAILED, e),
        Err(OpenError::Create(e)) => return err(ERR_VALIDATE_FAILED, format!("create: {e}")),
    };
    let mut inst = opened.instance;
    let prepared = match inst.prepare(&ProcessSettings {
        sample_rate,
        max_block: block,
        offline: true,
    }) {
        Ok(p) => p,
        Err(e) => return err(ERR_VALIDATE_FAILED, format!("prepare: {e}")),
    };
    let (ins, outs) = (
        prepared.in_channels as usize,
        prepared.out_channels as usize,
    );
    if ins > 2 || !(1..=2).contains(&outs) {
        return err(
            ERR_VALIDATE_FAILED,
            format!("channel layout {ins} in / {outs} out is not supported"),
        );
    }
    let n = block as usize;
    let input: Vec<Vec<f32>> = (0..ins)
        .map(|_| (0..n).map(|i| 0.25 * ((i as f32) * 0.05).sin()).collect())
        .collect();
    let in_refs: Vec<&[f32]> = input.iter().map(|v| v.as_slice()).collect();
    let mut out_bufs: Vec<Vec<f32>> = (0..outs).map(|_| vec![0.0; n]).collect();
    let mut peak = 0.0f32;
    for b in 0..BLOCKS {
        let events: Vec<MidiEvent> = match (prepared.takes_events, b) {
            (true, 0) => vec![MidiEvent::note_on(0, 0, 60, 100)],
            (true, 4) => vec![MidiEvent::note_off(0, 0, 60)],
            _ => Vec::new(),
        };
        let mut out_refs: Vec<&mut [f32]> = out_bufs.iter_mut().map(|v| v.as_mut_slice()).collect();
        let mut blk = Block {
            input: &in_refs,
            output: &mut out_refs,
            transport: Transport::default(),
        };
        if let Err(e) = inst.process_with_key(&mut blk, &events, &[]) {
            let why = match e {
                ProcessError::BadOutput => {
                    "the plug-in produced audio that is not a number (NaN or infinity)".into()
                }
                other => format!("{other:?}"),
            };
            return err(ERR_VALIDATE_FAILED, format!("process: {why}"));
        }
        for v in out_bufs.iter().flatten() {
            peak = peak.max(v.abs());
        }
    }
    inst.stop_processing();
    let state_bytes = match inst.save_state() {
        Ok(s) => {
            let len = s.to_bytes().len();
            if let Err(e) = inst.load_state(&s) {
                return err(ERR_VALIDATE_FAILED, format!("load state: {e}"));
            }
            len as u32
        }
        Err(e) => return err(ERR_VALIDATE_FAILED, format!("save state: {e}")),
    };
    if let Err(e) = inst.unprepare() {
        return err(ERR_VALIDATE_FAILED, format!("unprepare: {e}"));
    }
    let report = ValidateReport {
        name: opened.name,
        instrument: opened.is_instrument,
        in_channels: ins as u32,
        out_channels: outs as u32,
        event_inputs: u32::from(prepared.takes_events),
        latency: prepared.latency,
        parameters: inst.parameters().len() as u32,
        blocks: BLOCKS,
        peak,
        state_bytes,
    };
    drop(inst);
    if report.name.len() > MAX_STRING {
        return err(ERR_VALIDATE_FAILED, "class name too long to report");
    }
    Message::ValidateResult(report)
}
