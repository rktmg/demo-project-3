//! File > Export MIDI File...: a standard MIDI file of every MIDI track (`MockProject::exportMidiFile`). Clips are written at
//! their place on the timeline; a looped clip is written out first; a frozen track exports the MIDI clips it keeps.
use yamaar_midi::smf_write::{SmfSong, SmfTrack};
use yamaar_midi::types::{ControlEvent, ControlKind, Note};
use yamaar_model::{Clip, ClipKind, Project, TrackKind};

fn kind_of(k: i64) -> ControlKind {
    match k {
        1 => ControlKind::PitchBend,
        2 => ControlKind::ChannelPressure,
        3 => ControlKind::PolyPressure,
        _ => ControlKind::CC,
    }
}

/// `Clip::expandLoop`: the content before `loopLength` repeated to the clip end (a pass ends where the next starts).
fn expanded(c: &Clip) -> (Vec<Note>, Vec<ControlEvent>) {
    let notes: Vec<Note> = c
        .notes
        .iter()
        .map(|n| Note {
            id: n.id as i32,
            pitch: n.pitch as i32,
            start: n.start,
            length: n.length,
            velocity: n.velocity.round() as i32,
            selected: false,
        })
        .collect();
    let controls: Vec<ControlEvent> = c
        .controls
        .iter()
        .map(|e| ControlEvent {
            id: e.id as i32,
            kind: kind_of(e.kind),
            number: e.number as i32,
            beat: e.beat,
            value: e.value as i32,
            selected: false,
        })
        .collect();
    let lp = c.raw.get("loopLength").map_or(0.0, |v| v.f64_or(0.0));
    if lp <= 0.0 {
        return (notes, controls);
    }
    let (mut on, mut oc) = (Vec::new(), Vec::new());
    let mut off = 0.0f64;
    while off < c.length - 1e-9 {
        for n in &notes {
            if n.start >= lp - 1e-9 || off + n.start >= c.length - 1e-9 {
                continue;
            }
            let mut m = n.clone();
            m.start += off;
            m.length = n.length.min(lp - n.start);
            on.push(m);
        }
        for e in &controls {
            if e.beat >= lp - 1e-9 || off + e.beat >= c.length - 1e-9 {
                continue;
            }
            let mut m = e.clone();
            m.beat += off;
            oc.push(m);
        }
        off += lp;
    }
    (on, oc)
}

/// The song to write, or the reason there is nothing to export.
pub fn song_from_project(p: &Project, include_muted: bool) -> Result<SmfSong, String> {
    let mut song = SmfSong {
        name: p.name.clone(),
        bpm: p.settings.bpm,
        tempos: yamaar_model::tempo::changes(p)
            .iter()
            .map(|t| (t.beat, t.bpm))
            .collect(),
        sig_num: p.settings.sig_num as i32,
        sig_den: p.settings.sig_den as i32,
        tracks: Vec::new(),
    };
    for t in &p.tracks {
        if t.kind != TrackKind::Midi || (t.mute && !include_muted) {
            continue;
        }
        let mut st = SmfTrack {
            name: t.name.clone(),
            channel: t.midi_channel as i32,
            ..Default::default()
        };
        let frozen = t.freeze_clip_id().is_some();
        let own: Vec<Clip> = if frozen { t.freeze_clips() } else { Vec::new() };
        let source: Vec<&Clip> = if frozen {
            own.iter().collect()
        } else {
            p.clips.iter().collect()
        };
        for c in source {
            if c.track_id != t.id || c.kind != ClipKind::Midi {
                continue;
            }
            let (notes, controls) = expanded(c);
            for n in notes {
                if n.start >= c.length - 1e-9 || n.length <= 0.0 {
                    continue;
                }
                let mut m = n.clone();
                m.start += c.start;
                m.length = n.length.min(c.length - n.start);
                st.notes.push(m);
            }
            for e in controls {
                if e.beat >= c.length - 1e-9 {
                    continue;
                }
                let mut m = e.clone();
                m.beat += c.start;
                st.controls.push(m);
            }
        }
        yamaar_midi::ops::fix_overlaps(&mut st.notes); // clips that overlap on one track: never two notes of one pitch at once
        song.tracks.push(st);
    }
    if song.tracks.is_empty() {
        return Err("The project has no MIDI tracks to export.".into());
    }
    Ok(song)
}

/// Writes the file and reads it back; `Ok` is the path text for the status line.
pub fn export_midi_file(p: &Project, path: &std::path::Path) -> Result<(), String> {
    let song = song_from_project(p, true)?;
    let r = yamaar_midi::smf_write::write_midi_file(&song, path);
    if r.is_empty() {
        Ok(())
    } else {
        Err(r)
    }
}
