//! Standard MIDI file export (`Midi/SmfExport.cpp`): a type 1 file at 960 ticks per beat. Track 0 carries the song name, the
//! tempo and the time signature; each MIDI track of the project becomes one track with its name, channel, notes and
//! controller events. Times are absolute beats of the song.
//!
//! The original builds the file with `juce::MidiFile`; this writer follows that class's documented conventions (events in
//! time order, controllers before note-offs before note-ons at one tick, running status, an end-of-track marker). Whether the
//! BYTES equal what JUCE writes is UNVERIFIED (JUCE is not available here): the file is read back and compared event by
//! event with the song, like the original does.
use crate::types::{control_max, control_min, ControlEvent, ControlKind, Note, TICKS_PER_BEAT};

#[derive(Clone, Debug, Default)]
pub struct SmfTrack {
    pub name: String,
    /// 1..16
    pub channel: i32,
    pub notes: Vec<Note>,
    pub controls: Vec<ControlEvent>,
}

#[derive(Clone, Debug)]
pub struct SmfSong {
    pub name: String,
    pub bpm: f64,
    /// Later tempo changes: (beat, tempo).
    pub tempos: Vec<(f64, f64)>,
    pub sig_num: i32,
    pub sig_den: i32,
    pub tracks: Vec<SmfTrack>,
}

pub fn beat_to_tick(beat: f64) -> i32 {
    (beat * TICKS_PER_BEAT as f64).round() as i32
}
fn ch0(channel: i32) -> i32 {
    channel.clamp(1, 16)
}

fn vlq(out: &mut Vec<u8>, mut v: u32) {
    let mut buf = [0u8; 5];
    let mut n = 0;
    buf[0] = (v & 0x7f) as u8;
    v >>= 7;
    n += 1;
    while v > 0 {
        buf[n] = ((v & 0x7f) as u8) | 0x80;
        v >>= 7;
        n += 1;
    }
    for i in (0..n).rev() {
        out.push(buf[i]);
    }
}

/// An event: absolute tick, ordering rank at one tick (0 controller / meta, 1 note-off, 2 note-on) and its bytes.
struct Ev {
    tick: i32,
    rank: u8,
    bytes: Vec<u8>,
}

fn control_bytes(e: &ControlEvent, channel: i32) -> Vec<u8> {
    let c = (ch0(channel) - 1) as u8;
    match e.kind {
        ControlKind::PitchBend => {
            let v = (e.value + 8192).clamp(0, 16383);
            vec![0xE0 | c, (v & 0x7f) as u8, (v >> 7) as u8]
        }
        ControlKind::ChannelPressure => vec![0xD0 | c, e.value.clamp(0, 127) as u8],
        ControlKind::PolyPressure => vec![
            0xA0 | c,
            e.number.clamp(0, 127) as u8,
            e.value.clamp(0, 127) as u8,
        ],
        ControlKind::CC => vec![
            0xB0 | c,
            e.number.clamp(0, 127) as u8,
            e.value.clamp(0, 127) as u8,
        ],
    }
}

fn meta(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut v = vec![0xFF, kind];
    vlq(&mut v, data.len() as u32);
    v.extend_from_slice(data);
    v
}

fn track_chunk(events: &mut [Ev], end_tick: i32) -> Vec<u8> {
    events.sort_by_key(|e| (e.tick, e.rank));
    let mut body = Vec::new();
    let mut last_tick = 0i32;
    let mut last_status = 0u8;
    for e in events.iter() {
        vlq(&mut body, (e.tick - last_tick).max(0) as u32);
        last_tick = e.tick.max(last_tick);
        let status = e.bytes[0];
        if status == last_status && (status & 0xf0) != 0xf0 && e.bytes.len() > 1 {
            body.extend_from_slice(&e.bytes[1..]);
        } else {
            body.extend_from_slice(&e.bytes);
        }
        last_status = status;
    }
    vlq(&mut body, (end_tick - last_tick).max(0) as u32);
    body.extend_from_slice(&[0xFF, 0x2F, 0x00]);
    let mut out = b"MTrk".to_vec();
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend(body);
    out
}

/// The bytes of the file.
pub fn build_midi_file(song: &SmfSong) -> Vec<u8> {
    let mut chunks: Vec<Vec<u8>> = Vec::new();
    let tempo = |bpm: f64| {
        let us = (60_000_000.0 / bpm.clamp(1.0, 1000.0)).round() as u32;
        meta(0x51, &[(us >> 16) as u8, (us >> 8) as u8, us as u8])
    };
    let mut cond = vec![
        Ev {
            tick: 0,
            rank: 0,
            bytes: meta(3, song.name.as_bytes()),
        },
        Ev {
            tick: 0,
            rank: 0,
            bytes: tempo(song.bpm),
        },
    ];
    let den = song.sig_den.clamp(1, 32);
    let (mut n, mut pow) = (1, 0u8);
    while n < den {
        n <<= 1;
        pow += 1;
    }
    cond.push(Ev {
        tick: 0,
        rank: 0,
        bytes: meta(0x58, &[song.sig_num.clamp(1, 32) as u8, pow, 1, 8]),
    });
    let mut last = 0.0f64;
    for &(beat, bpm) in &song.tempos {
        cond.push(Ev {
            tick: beat_to_tick(beat),
            rank: 0,
            bytes: tempo(bpm),
        });
        last = last.max(beat);
    }
    for t in &song.tracks {
        for n in &t.notes {
            last = last.max(n.end());
        }
        for e in &t.controls {
            last = last.max(e.beat);
        }
    }
    chunks.push(track_chunk(&mut cond, beat_to_tick(last)));
    for t in &song.tracks {
        let mut ev = vec![Ev {
            tick: 0,
            rank: 0,
            bytes: meta(3, t.name.as_bytes()),
        }];
        for e in &t.controls {
            ev.push(Ev {
                tick: beat_to_tick(e.beat),
                rank: 0,
                bytes: control_bytes(e, t.channel),
            });
        }
        let c = (ch0(t.channel) - 1) as u8;
        let mut end = 0;
        for n in &t.notes {
            let a = beat_to_tick(n.start);
            let b = (a + 1).max(beat_to_tick(n.end()));
            let p = n.pitch.clamp(0, 127) as u8;
            ev.push(Ev {
                tick: b,
                rank: 1,
                bytes: vec![0x80 | c, p, 0],
            });
            ev.push(Ev {
                tick: a,
                rank: 2,
                bytes: vec![0x90 | c, p, n.velocity.clamp(1, 127) as u8],
            });
        }
        for e in &ev {
            end = end.max(e.tick);
        }
        chunks.push(track_chunk(&mut ev, end));
    }
    let mut out = b"MThd".to_vec();
    out.extend_from_slice(&6u32.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&(chunks.len() as u16).to_be_bytes());
    out.extend_from_slice(&(TICKS_PER_BEAT as u16).to_be_bytes());
    for c in chunks {
        out.extend(c);
    }
    out
}

type Tup = (i32, i32, i32, i32);

fn expected(t: &SmfTrack) -> Vec<Tup> {
    let mut v = Vec::new();
    for n in &t.notes {
        let a = beat_to_tick(n.start);
        let b = (a + 1).max(beat_to_tick(n.end()));
        v.push((a, 0, n.pitch.clamp(0, 127), n.velocity.clamp(1, 127)));
        v.push((b, 1, n.pitch.clamp(0, 127), 0));
    }
    for e in &t.controls {
        let num = if e.kind == ControlKind::CC || e.kind == ControlKind::PolyPressure {
            e.number
        } else {
            0
        };
        v.push((
            beat_to_tick(e.beat),
            2 + e.kind as i32,
            num,
            e.value.clamp(control_min(e.kind), control_max(e.kind)),
        ));
    }
    v.sort();
    v
}

/// What a MIDI file holds, as comparable tuples per track (the first track is the conductor).
struct Parsed {
    ticks_per_beat: i32,
    /// Every tempo event: (tick, microseconds per beat).
    tempos: Vec<(i32, u32)>,
    sig: Option<(i32, i32)>,
    tracks: Vec<(Vec<Tup>, Vec<u8>)>,
}

fn parse(bytes: &[u8]) -> Result<Parsed, String> {
    let bad = || "the written file could not be read back".to_string();
    if bytes.get(0..4) != Some(b"MThd") {
        return Err(bad());
    }
    let ntrk = u16::from_be_bytes([
        *bytes.get(10).ok_or_else(bad)?,
        *bytes.get(11).ok_or_else(bad)?,
    ]) as usize;
    let tpb = u16::from_be_bytes([
        *bytes.get(12).ok_or_else(bad)?,
        *bytes.get(13).ok_or_else(bad)?,
    ]) as i32;
    let mut p = Parsed {
        ticks_per_beat: tpb,
        tempos: Vec::new(),
        sig: None,
        tracks: Vec::new(),
    };
    let mut i = 14;
    for _ in 0..ntrk {
        if bytes.get(i..i + 4) != Some(b"MTrk") {
            return Err(bad());
        }
        let len =
            u32::from_be_bytes([bytes[i + 4], bytes[i + 5], bytes[i + 6], bytes[i + 7]]) as usize;
        let end = i + 8 + len;
        if end > bytes.len() {
            return Err(bad());
        }
        let mut j = i + 8;
        let (mut tick, mut status) = (0i32, 0u8);
        let (mut ev, mut chans) = (Vec::new(), Vec::new());
        while j < end {
            let mut d = 0u32;
            loop {
                let b = bytes[j];
                j += 1;
                d = (d << 7) | (b & 0x7f) as u32;
                if b & 0x80 == 0 {
                    break;
                }
            }
            tick += d as i32;
            let first = bytes[j];
            if first == 0xFF {
                let kind = bytes[j + 1];
                let mut k = j + 2;
                let mut l = 0usize;
                loop {
                    let b = bytes[k];
                    k += 1;
                    l = (l << 7) | (b & 0x7f) as usize;
                    if b & 0x80 == 0 {
                        break;
                    }
                }
                if kind == 0x51 && l == 3 {
                    p.tempos.push((
                        tick,
                        u32::from_be_bytes([0, bytes[k], bytes[k + 1], bytes[k + 2]]),
                    ));
                }
                if kind == 0x58 && l >= 2 {
                    p.sig = Some((bytes[k] as i32, 1 << bytes[k + 1]));
                }
                j = k + l;
                continue;
            }
            if first & 0x80 != 0 {
                status = first;
                j += 1;
            }
            let ch = status & 0x0f;
            let (a, b) = match status & 0xf0 {
                0xC0 | 0xD0 => {
                    let a = bytes[j];
                    j += 1;
                    (a, 0)
                }
                _ => {
                    let (a, b) = (bytes[j], bytes[j + 1]);
                    j += 2;
                    (a, b)
                }
            };
            chans.push(ch);
            match status & 0xf0 {
                0x90 if b > 0 => ev.push((tick, 0, a as i32, b as i32)),
                0x90 | 0x80 => ev.push((tick, 1, a as i32, 0)),
                0xB0 => ev.push((tick, 2, a as i32, b as i32)),
                0xE0 => ev.push((tick, 3, 0, ((b as i32) << 7 | a as i32) - 8192)),
                0xD0 => ev.push((tick, 4, 0, a as i32)),
                0xA0 => ev.push((tick, 5, a as i32, b as i32)),
                _ => {}
            }
        }
        ev.sort();
        p.tracks.push((ev, chans));
        i = end;
    }
    Ok(p)
}

/// Compares file bytes with the song: "" = the same notes, controllers, tempo and time signature, else the first difference.
pub fn compare_midi_file(bytes: &[u8], song: &SmfSong) -> String {
    let p = match parse(bytes) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if p.ticks_per_beat != TICKS_PER_BEAT {
        return format!("the file has {} ticks per beat", p.ticks_per_beat);
    }
    if p.tracks.len() != song.tracks.len() + 1 {
        return format!(
            "the file has {} tracks instead of {}",
            p.tracks.len(),
            song.tracks.len() + 1
        );
    }
    let wrong = |us: u32, bpm: f64| {
        let want = (60_000_000.0 / bpm.clamp(1.0, 1000.0)).round();
        (60_000_000.0 / f64::from(us) - bpm).abs() >= 0.01 && (f64::from(us) - want).abs() > 1.0
    };
    let mut tempos = vec![(0.0, song.bpm)];
    tempos.extend_from_slice(&song.tempos);
    let mut there = p.tempos.iter().zip(&tempos);
    if p.tempos.len() != tempos.len()
        || there.any(|((tick, us), (beat, bpm))| *tick != beat_to_tick(*beat) || wrong(*us, *bpm))
    {
        return "the tempo was not written correctly".into();
    }
    let den = song.sig_den.clamp(1, 32);
    let mut dd = 1;
    while dd < den {
        dd <<= 1;
    }
    if p.sig != Some((song.sig_num.clamp(1, 32), dd)) {
        return "the time signature was not written correctly".into();
    }
    for (i, t) in song.tracks.iter().enumerate() {
        let (got, chans) = &p.tracks[i + 1];
        if chans.iter().any(|c| *c as i32 != ch0(t.channel) - 1) {
            return format!("track {} has an event on the wrong channel", i + 1);
        }
        let want = expected(t);
        if got.len() != want.len() {
            return format!(
                "track {} has {} events instead of {}",
                i + 1,
                got.len(),
                want.len()
            );
        }
        for (k, (g, w)) in got.iter().zip(&want).enumerate() {
            if g != w {
                return format!("track {}: event {} differs (tick {})", i + 1, k + 1, w.0);
            }
        }
    }
    String::new()
}

/// Writes the file, reads it back and compares every event with the song. "" = written and verified, else the reason.
pub fn write_midi_file(song: &SmfSong, target: &std::path::Path) -> String {
    let bytes = build_midi_file(song);
    if let Some(dir) = target.parent() {
        if !dir.as_os_str().is_empty() && std::fs::create_dir_all(dir).is_err() {
            return "the folder could not be created".into();
        }
    }
    if std::fs::write(target, &bytes).is_err() {
        return "the file could not be written (check the folder's permissions)".into();
    }
    let back = match std::fs::read(target) {
        Ok(b) => b,
        Err(_) => return "the written file could not be read back".into(),
    };
    let diff = compare_midi_file(&back, song);
    if diff.is_empty() {
        String::new()
    } else {
        format!("the written file does not match the project: {diff}")
    }
}
