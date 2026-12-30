//! yamaar-midi — MIDI files (Standard MIDI File reader). Devices, recording and count-in are NOT STARTED.
//!
//! The reader follows the behaviour of the original's MIDI import: every track with notes becomes one part, note lengths
//! come from the matching note-off (a missing one gives a quarter beat), starts are clamped at 0, lengths at 1/64 beat,
//! SMPTE timing is read (placed on the beat grid at 120 BPM), at most 64 parts are kept.

pub mod chords;
pub mod names;
pub mod ops;
pub mod rng;
pub mod scales;
pub mod smf_write;
pub mod types;

/// One note: MIDI pitch, velocity 1..127, start and length in beats.
#[derive(Clone, Debug, PartialEq)]
pub struct MidiNote {
    pub pitch: u8,
    pub velocity: u8,
    pub start: f64,
    pub length: f64,
}

/// The notes of one MIDI-file track.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub notes: Vec<MidiNote>,
    /// End of the last note, in beats.
    pub end: f64,
}

fn be16(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]))
}

fn be32(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes([
        *b.get(i)?,
        *b.get(i + 1)?,
        *b.get(i + 2)?,
        *b.get(i + 3)?,
    ]))
}

fn vlq(b: &[u8], i: &mut usize) -> Option<u32> {
    let mut v: u32 = 0;
    for _ in 0..4 {
        let x = *b.get(*i)?;
        *i += 1;
        v = (v << 7) | (x & 0x7f) as u32;
        if x & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

/// Reads a Standard MIDI File (formats 0 / 1 / 2, running status, meta and sysex events skipped).
pub fn read_smf(bytes: &[u8], file_name: &str) -> Result<Vec<Part>, String> {
    let bad = || format!("\"{file_name}\" is not a readable MIDI file.");
    if bytes.get(0..4) != Some(b"MThd") {
        return Err(bad());
    }
    let hlen = be32(bytes, 4).ok_or_else(bad)? as usize;
    let ntrks = be16(bytes, 10).ok_or_else(bad)? as usize;
    let division = be16(bytes, 12).ok_or_else(bad)?;
    if division == 0 {
        return Err(bad());
    }
    // PPQ files count ticks per quarter note. SMPTE files count ticks per frame at a frame rate: they are absolute time, so
    // they are placed on the beat grid at 120 BPM (two beats per second), the tempo a file without tempo events has.
    let tpq = if division & 0x8000 != 0 {
        let fps = match -((division >> 8) as u8 as i8) {
            24 => 24.0,
            25 => 25.0,
            29 => 29.97,
            30 => 30.0,
            _ => {
                return Err(format!(
                "\"{file_name}\" has an unknown SMPTE frame rate. Save it with beats (PPQ) timing."
            ))
            }
        };
        let ticks_per_frame = (division & 0xff) as f64;
        if ticks_per_frame == 0.0 {
            return Err(bad());
        }
        fps * ticks_per_frame / 2.0
    } else {
        division as f64
    };
    let mut pos = 8 + hlen;
    let mut parts = Vec::new();
    for _ in 0..ntrks {
        if bytes.get(pos..pos + 4) != Some(b"MTrk") {
            break;
        }
        let len = be32(bytes, pos + 4).ok_or_else(bad)? as usize;
        let end = (pos + 8 + len).min(bytes.len());
        let mut i = pos + 8;
        pos = pos + 8 + len;
        let mut t: u64 = 0;
        let mut status: u8 = 0;
        let mut name = String::new();
        let mut open: Vec<(u8, u8, u64, u8)> = Vec::new(); // channel, pitch, start tick, velocity
        let mut notes: Vec<(u8, u8, u64, u64)> = Vec::new(); // pitch, vel, start, end
        while i < end {
            let Some(dt) = vlq(bytes, &mut i) else { break };
            t += dt as u64;
            let Some(&b0) = bytes.get(i) else { break };
            let st = if b0 & 0x80 != 0 {
                i += 1;
                if b0 < 0xf0 {
                    status = b0;
                }
                b0
            } else {
                status
            };
            match st {
                0xff => {
                    let Some(&ty) = bytes.get(i) else { break };
                    i += 1;
                    let Some(l) = vlq(bytes, &mut i) else { break };
                    let data = bytes
                        .get(i..(i + l as usize).min(bytes.len()))
                        .unwrap_or(&[]);
                    if ty == 0x03 && name.is_empty() {
                        name = String::from_utf8_lossy(data).trim().to_string();
                    }
                    i += l as usize;
                    if ty == 0x2f {
                        break;
                    }
                }
                0xf0 | 0xf7 => {
                    let Some(l) = vlq(bytes, &mut i) else { break };
                    i += l as usize;
                }
                s if s >= 0x80 => {
                    let two = !matches!(s & 0xf0, 0xc0 | 0xd0);
                    let Some(&d1) = bytes.get(i) else { break };
                    let d2 = if two {
                        bytes.get(i + 1).copied().unwrap_or(0)
                    } else {
                        0
                    };
                    i += if two { 2 } else { 1 };
                    let ch = s & 0x0f;
                    match s & 0xf0 {
                        0x90 if d2 > 0 => open.push((ch, d1, t, d2)),
                        0x80 | 0x90 => {
                            if let Some(k) = open.iter().position(|o| o.0 == ch && o.1 == d1) {
                                let o = open.remove(k);
                                notes.push((o.1, o.3, o.2, t));
                            }
                        }
                        _ => {}
                    }
                }
                _ => break,
            }
        }
        // notes without a note-off last a quarter beat
        for o in open {
            notes.push((o.1, o.3, o.2, o.2 + (tpq / 4.0) as u64));
        }
        notes.sort_by_key(|n| (n.2, n.0));
        let mut part = Part {
            name,
            notes: Vec::new(),
            end: 0.0,
        };
        for (pitch, vel, s, e) in notes {
            let start = s as f64 / tpq;
            let length = ((e as f64 - s as f64) / tpq).max(1.0 / 64.0);
            part.end = part.end.max(start + length);
            part.notes.push(MidiNote {
                pitch,
                velocity: vel.clamp(1, 127),
                start,
                length,
            });
        }
        if !part.notes.is_empty() {
            parts.push(part);
        }
    }
    if parts.is_empty() {
        return Err(format!("\"{file_name}\" has no notes."));
    }
    parts.truncate(64);
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn smf(tracks: &[Vec<u8>], division: u16) -> Vec<u8> {
        let mut v = b"MThd".to_vec();
        v.extend_from_slice(&6u32.to_be_bytes());
        v.extend_from_slice(&1u16.to_be_bytes());
        v.extend_from_slice(&(tracks.len() as u16).to_be_bytes());
        v.extend_from_slice(&division.to_be_bytes());
        for t in tracks {
            v.extend_from_slice(b"MTrk");
            v.extend_from_slice(&(t.len() as u32).to_be_bytes());
            v.extend_from_slice(t);
        }
        v
    }

    #[test]
    fn reads_names_notes_running_status_and_missing_note_off() {
        // track: name "Lead", note 60 for one beat (96 ticks), running-status note 64 for half a beat, note 67 never ends
        let t = vec![
            0x00, 0xff, 0x03, 0x04, b'L', b'e', b'a', b'd', //
            0x00, 0x90, 60, 100, //
            0x60, 0x80, 60, 0, //
            0x00, 0x90, 64, 90, //
            0x30, 0x90, 64, 0, // running status note-on velocity 0 = off
            0x00, 0x90, 67, 80, //
            0x00, 0xff, 0x2f, 0x00,
        ];
        let empty = vec![0x00, 0xff, 0x2f, 0x00];
        let parts = read_smf(&smf(&[empty, t], 96), "x.mid").unwrap();
        assert_eq!(parts.len(), 1, "the track without notes is skipped");
        let p = &parts[0];
        assert_eq!(p.name, "Lead");
        assert_eq!(p.notes.len(), 3);
        assert_eq!(
            (
                p.notes[0].pitch,
                p.notes[0].start,
                p.notes[0].length,
                p.notes[0].velocity
            ),
            (60, 0.0, 1.0, 100)
        );
        assert_eq!(
            (p.notes[1].pitch, p.notes[1].start, p.notes[1].length),
            (64, 1.0, 0.5)
        );
        assert_eq!((p.notes[2].pitch, p.notes[2].length), (67, 0.25));
        assert!((p.end - 1.75).abs() < 1e-9);
    }

    #[test]
    fn smpte_timing_is_read_as_absolute_time_at_120_bpm() {
        // 25 fps x 40 ticks per frame = 1000 ticks per second = 500 ticks per beat at 120 BPM
        // note on at 0, note off after a delta of 500 ticks (0x83 0x74), end of track
        let t = vec![
            0x00, 0x90, 60, 100, 0x83, 0x74, 0x80, 60, 0, 0x00, 0xff, 0x2f, 0x00,
        ];
        let parts = read_smf(&smf(&[t], 0xE728), "s.mid").unwrap();
        assert_eq!(parts[0].notes.len(), 1);
        assert!(
            (parts[0].notes[0].length - 1.0).abs() < 1e-9,
            "500 ticks = one beat"
        );
    }

    #[test]
    fn refuses_bad_smpte_and_empty_files() {
        assert!(read_smf(b"nope", "a.mid")
            .unwrap_err()
            .contains("not a readable MIDI file"));
        // an unknown SMPTE frame rate (-16 fps) is refused with the reason
        assert!(read_smf(&smf(&[], 0xF028), "b.mid")
            .unwrap_err()
            .contains("SMPTE"));
        assert!(read_smf(&smf(&[vec![0x00, 0xff, 0x2f, 0x00]], 96), "c.mid")
            .unwrap_err()
            .contains("has no notes"));
    }
}
