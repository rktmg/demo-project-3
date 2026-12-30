//! Hosted plug-in slot set-up, Nebula note events, program points and sidechain alignment used while building.

use super::*;

/// Starts `strip`'s sources `e` frames earlier and holds its outgoing routes back by the same amount, so what the listener of
/// a sidechain hears from it is further ahead while everything the strip sends on stays aligned.
pub(super) fn shift_earlier(strip: &mut Strip, e: i64) {
    if e <= 0 {
        return;
    }
    strip.latency += e;
    for slot in strip.fx.iter_mut() {
        slot.lane_shift += e;
    }
    for c in strip.clips.iter_mut() {
        c.start_frame -= e;
        if c.start_frame < 0 {
            c.source_offset_frames -= c.start_frame;
            c.frames += c.start_frame;
            c.start_frame = 0;
        }
    }
    for n in strip.notes.iter_mut() {
        n.start_frame -= e;
        n.end_frame -= e;
    }
    for p in strip.programs.iter_mut() {
        p.frame -= e;
    }
    for p in strip.synth_level.iter_mut().skip(1) {
        p.frame -= e;
    }
    let more = |d: &Option<DelayLine>| (d.as_ref().map_or(0, |d| d.delay() as i64) + e) as usize;
    strip.main_delay = Some(DelayLine::new(more(&strip.main_delay)));
    for sp in strip.sends.iter_mut() {
        if sp.factor > 0.0 || sp.curve.is_some() {
            sp.delay = Some(DelayLine::new(more(&sp.delay)));
        }
    }
}

/// Puts the sidechain key of every listening effect on the same timeline frame as the effect's own input. A key is the
/// post-insert signal of its source strip, which is `latency - own inserts` frames ahead of the block position; the listening
/// effect's input is `latency - inserts before it` ahead. A key that is further ahead is delayed; a key that is behind makes
/// its source start earlier (and hold its outputs back), because the listener's input cannot be delayed.
pub(super) fn align_sidechains(strips: &mut [Strip], edges: &[(usize, usize)]) {
    if edges.is_empty() {
        return;
    }
    let own = |s: &Strip| -> i64 { s.fx.iter().map(|x| x.proc.latency_frames() as i64).sum() };
    for _ in 0..=strips.len() {
        let mut changed = false;
        for j in 0..strips.len() {
            let mut before = 0i64;
            for k in 0..strips[j].fx.len() {
                if let Some(src) = strips[j].fx[k].key {
                    let comp = (strips[j].latency - before).max(0);
                    let key = strips[src].latency - own(&strips[src]);
                    if key < comp {
                        shift_earlier(&mut strips[src], comp - key);
                        changed = true;
                    }
                }
                before += strips[j].fx[k].proc.latency_frames() as i64;
            }
        }
        if !changed {
            break;
        }
    }
    for j in 0..strips.len() {
        let mut before = 0i64;
        for k in 0..strips[j].fx.len() {
            if let Some(src) = strips[j].fx[k].key {
                let comp = (strips[j].latency - before).max(0);
                let key = strips[src].latency - own(&strips[src]);
                let d = (key - comp).clamp(0, crate::hosted::MAX_PDC_FRAMES);
                if d > 0 {
                    let slot = &mut strips[j].fx[k];
                    slot.key_delay = Some(DelayLine::new(d as usize));
                    slot.key_buf = (vec![0.0; CHUNK_FRAMES], vec![0.0; CHUNK_FRAMES]);
                }
            }
            before += strips[j].fx[k].proc.latency_frames() as i64;
        }
    }
}

pub(super) fn push_event(v: &mut Vec<HostEvent>, e: HostEvent, dropped: &mut u64) {
    if v.len() < v.capacity() {
        v.push(e);
    } else {
        *dropped += 1;
    }
}

/// What the live keyboard has for one hosted instrument.
pub(super) struct LiveKeyboard<'a> {
    pub(super) waiting: &'a mut Vec<HostEvent>,
    pub(super) held: &'a [HostEvent],
    pub(super) moved: Controls,
}

fn bit(pitch: u8) -> u128 {
    1u128 << (pitch & 127)
}

fn note(offset: u32, channel: u8, kind: HostEventKind) -> HostEvent {
    HostEvent {
        offset,
        channel,
        kind,
    }
}

fn note_off(channel: u8, pitch: u8) -> HostEvent {
    let kind = HostEventKind::NoteOff {
        pitch,
        velocity: 0.0,
    };
    note(0, channel, kind)
}

/// Whether handing `later` over before `earlier` would change what is left sounding.
fn must_follow(earlier: &HostEvent, later: &HostEvent) -> bool {
    use HostEventKind::{AllNotesOff, NoteOff, NoteOn};
    match (earlier.kind, later.kind) {
        (NoteOn { pitch: a, .. }, NoteOff { pitch: b, .. })
        | (NoteOff { pitch: a, .. }, NoteOn { pitch: b, .. }) => {
            a == b && earlier.channel == later.channel
        }
        (NoteOn { .. } | NoteOff { .. }, AllNotesOff)
        | (AllNotesOff, NoteOn { .. } | NoteOff { .. }) => true,
        _ => false,
    }
}

/// Tells an instrument to let go of everything it was given: the notes of the clips and of the player, the pedals, and
/// the pitch wheel of every channel where it was moved. "All notes off" follows, for a note the record might miss; not
/// "all sound off", which would cut the release that is to be heard.
pub(super) fn release_notes(events: &mut Vec<HostEvent>, given: &mut Given) {
    let mut dropped = 0;
    let mut keys = given.live;
    keys[0] |= given.clip;
    for (channel, mut over) in keys.into_iter().enumerate() {
        while over != 0 {
            let pitch = over.trailing_zeros() as u8;
            over &= over - 1;
            push_event(events, note_off(channel as u8, pitch), &mut dropped);
        }
    }
    for (cc, down) in [(64, given.moved.pedal), (66, given.moved.sostenuto)] {
        let mut down = down;
        while down != 0 {
            let channel = down.trailing_zeros() as u8;
            down &= down - 1;
            let kind = HostEventKind::ControlChange { cc, value: 0 };
            push_event(events, note(0, channel, kind), &mut dropped);
        }
    }
    for (channel, bend) in given.moved.bend.iter().enumerate() {
        if *bend != 0 {
            let kind = HostEventKind::PitchBend { value: 8192 };
            push_event(events, note(0, channel as u8, kind), &mut dropped);
        }
    }
    push_event(events, note(0, 0, HostEventKind::AllNotesOff), &mut dropped);
    // (in the order a plug-in expects within one frame: "all notes off", the note-offs, the controllers)
    events.sort_unstable_by_key(|e| e.order_key());
    given.live = [0; 16];
    given.clip = 0;
    given.caught = false;
    given.moved = Controls::default();
}

/// Queues the live events that arrived since the last block, all at its start (pedal moves not before `pedal_from`). Where one block holds a press and a release of
/// the same key, the later one goes a frame further on: at one frame, note-offs are handed over first.
fn queue_live(
    events: &mut Vec<HostEvent>,
    waiting: &mut Vec<HostEvent>,
    given: &mut Given,
    frames: usize,
    pedal_from: u32,
    dropped: &mut u64,
) {
    let first = events.len();
    let last = frames.saturating_sub(1) as u32;
    for mut e in waiting.drain(..) {
        let after = events[first..]
            .iter()
            .filter(|x| must_follow(x, &e))
            .map(|x| x.offset + 1)
            .max();
        e.offset = after.unwrap_or(0).min(last);
        if matches!(e.kind, HostEventKind::ControlChange { cc: 64 | 66, .. }) {
            e.offset = e.offset.max(pedal_from).min(last);
        }
        let channel = usize::from(e.channel & 15);
        match e.kind {
            HostEventKind::NoteOn { pitch, .. } => given.live[channel] |= bit(pitch),
            HostEventKind::NoteOff { pitch, .. } => given.live[channel] &= !bit(pitch),
            // (it ends notes, not the pedals or the wheel: `match_controls` puts those back)
            HostEventKind::AllNotesOff => {
                given.live = [0; 16];
                given.clip = 0;
                given.caught = false;
            }
            kind => given.moved.follow(e.channel, kind),
        }
        push_event(events, e, dropped);
    }
}

/// Brings the live keys the plug-in holds in line with the keys that are down: a key it does not have (it was loaded again,
/// or was bypassed when the key went down) is struck, and one that is no longer down (its track was disarmed, another
/// channel was chosen ...) is let go. A key it has already is left alone: it sounds on.
fn match_held(
    events: &mut Vec<HostEvent>,
    held: &[HostEvent],
    given: &mut Given,
    dropped: &mut u64,
) {
    let mut down = [0u128; 16];
    for h in held {
        if let HostEventKind::NoteOn { pitch, .. } = h.kind {
            let channel = usize::from(h.channel & 15);
            down[channel] |= bit(pitch);
            if given.live[channel] & bit(pitch) == 0 {
                push_event(events, *h, dropped);
            }
        }
    }
    for (channel, (had, down)) in given.live.iter_mut().zip(down).enumerate() {
        let mut over = *had & !down;
        while over != 0 {
            let pitch = over.trailing_zeros() as u8;
            over &= over - 1;
            push_event(events, note_off(channel as u8, pitch), dropped);
        }
        *had = down;
    }
}

/// Brings the pedals and pitch wheels the plug-in was given in line with where the player has them: back where nobody
/// holds them (the track was disarmed, the pedal was let go while the plug-in was not run, "all notes off" ...), and as the
/// player has them where the plug-in does not (it was loaded again, or the engine lifted a pedal at a stop or a jump, see
/// `host_slot`).
fn match_controls(
    events: &mut Vec<HostEvent>,
    player: &Controls,
    given: &mut Given,
    offset: u32,
    dropped: &mut u64,
) {
    for (cc, down, had) in [
        (64, player.pedal, given.moved.pedal),
        (66, player.sostenuto, given.moved.sostenuto),
    ] {
        let mut wrong = down ^ had;
        while wrong != 0 {
            let channel = wrong.trailing_zeros() as u8;
            wrong &= wrong - 1;
            let value = if down & (1 << channel) != 0 { 127 } else { 0 };
            let kind = HostEventKind::ControlChange { cc, value };
            push_event(events, note(offset, channel, kind), dropped);
        }
    }
    for (channel, (bend, had)) in player.bend.iter().zip(given.moved.bend).enumerate() {
        if *bend != had {
            let value = (i32::from(*bend) + 8192) as u16;
            let kind = HostEventKind::PitchBend { value };
            push_event(events, note(offset, channel as u8, kind), dropped);
        }
    }
    given.moved = *player;
}

/// Runs one hosted slot for one block: schedules the strip's notes (instrument), the automation points and the live
/// keyboard events, then lets the plug-in process. No allocation: every buffer was sized when the renderer was built.
pub(super) fn host_slot(
    slot: &mut FxSlot,
    notes: &[PlaybackNote],
    programs: &[ProgPoint],
    live: Option<LiveKeyboard>,
    dropped: &mut u64,
    position: i64,
    play: bool,
    (bpm, beat, rate): (f64, Option<f64>, f64),
    (shared_key, own_key): (Option<(&[f32], &[f32])>, bool),
    l: &mut [f32],
    r: &mut [f32],
) {
    let m = l.len();
    let end = position + m as i64;
    let FxSlot {
        proc,
        events,
        pts,
        hlanes,
        lane_shift,
        bypassed,
        instrument,
        dry,
        expect,
        given,
        key_buf,
        fade,
        ..
    } = slot;
    let Proc::Hosted(h) = proc else {
        return;
    };
    events.clear();
    pts.clear();
    if *instrument {
        // (a bypassed plug-in is not run: what it holds stays as it was)
        let mut now = *given;
        // nobody plays this instrument any more: nobody is left to hold a key or the pedal either
        let (waiting, held, moved) = match live {
            Some(k) => (Some(k.waiting), k.held, k.moved),
            None => (None, &[][..], Controls::default()),
        };
        if now.unknown && !*bypassed {
            // end all notes, and put every pedal and wheel where the player has it (each differs from the record below, so
            // each is sent once)
            push_event(events, note(0, 0, HostEventKind::AllNotesOff), dropped);
            now = Given::default();
            now.moved.pedal = !moved.pedal;
            now.moved.sostenuto = !moved.sostenuto;
            now.moved.bend = moved.bend.map(|b| b.wrapping_add(1));
        }
        // the keys on channel 0 that the player holds: the clips must not let them go or strike them again
        let mine = held.iter().fold(0u128, |keys, h| match h.kind {
            HostEventKind::NoteOn { pitch, .. } if h.channel == 0 => keys | bit(pitch),
            _ => keys,
        });
        let continuous = play && *expect == position;
        let jumped = play && !continuous;
        // whether a note of the clips sounded, or was let go, in this block
        let mut song = now.clip != 0;
        // the pedal of the player's keeps notes of the clips sounding after their end: a stop, a seek or a loop ends those
        // too, so the pedal is lifted for a moment (and pressed again below, see `match_pedal`)
        let lifted = !continuous && now.caught && (now.moved.pedal | now.moved.sostenuto) & 1 != 0;
        if !continuous {
            // a seek, a loop, a start or a stop: end what the clips had sounding
            if jumped && held.is_empty() && now.moved.pedal == 0 && now.moved.sostenuto == 0 {
                // nothing of the player's to keep: everything can go, whatever it is
                push_event(events, note(0, 0, HostEventKind::AllNotesOff), dropped);
                // (which does not move the wheel back)
                now = Given {
                    moved: Controls {
                        bend: now.moved.bend,
                        ..Controls::default()
                    },
                    ..Given::default()
                };
            } else {
                let mut over = now.clip & !mine;
                while over != 0 {
                    let pitch = over.trailing_zeros() as u8;
                    over &= over - 1;
                    push_event(events, note_off(0, pitch), dropped);
                }
                now.clip = 0;
            }
            song = false;
            now.caught = false;
            if lifted {
                for (cc, down) in [(64, &mut now.moved.pedal), (66, &mut now.moved.sostenuto)] {
                    if *down & 1 != 0 {
                        let kind = HostEventKind::ControlChange { cc, value: 0 };
                        push_event(events, note(0, 0, kind), dropped);
                        *down &= !1;
                    }
                }
            }
        }
        // (at least a frame after the lift)
        let again = u32::from(lifted && m > 1);
        if jumped {
            // program chase: the program the clips had last set before this position is in force again
            let i = programs.partition_point(|p| p.frame < position);
            if let Some(p) = programs[..i].last() {
                let kind = HostEventKind::ProgramChange { program: p.program };
                push_event(events, note(0, p.channel.unwrap_or(0), kind), dropped);
            }
            // re-trigger the notes that are already sounding
            for n in notes.iter() {
                if n.start_frame >= position {
                    break;
                }
                let pitch = n.pitch as u8;
                if n.end_frame > position && mine & bit(pitch) == 0 {
                    let velocity = n.velocity;
                    let kind = HostEventKind::NoteOn { pitch, velocity };
                    push_event(events, note(0, 0, kind), dropped);
                    now.clip |= bit(pitch);
                    song = true;
                }
            }
        }
        if play {
            let first = programs.partition_point(|p| p.frame < position);
            for p in programs[first..].iter().take_while(|p| p.frame < end) {
                let kind = HostEventKind::ProgramChange { program: p.program };
                let offset = (p.frame - position) as u32;
                push_event(events, note(offset, p.channel.unwrap_or(0), kind), dropped);
            }
            for n in notes.iter() {
                if n.start_frame >= end {
                    break;
                }
                let pitch = n.pitch as u8;
                if n.start_frame >= position {
                    let velocity = n.velocity;
                    let kind = HostEventKind::NoteOn { pitch, velocity };
                    let offset = (n.start_frame - position) as u32;
                    push_event(events, note(offset, 0, kind), dropped);
                    now.clip |= bit(pitch);
                    song = true;
                }
                if n.end_frame >= position && n.end_frame < end {
                    let offset = (n.end_frame - position) as u32;
                    let off = HostEvent {
                        offset,
                        ..note_off(0, pitch)
                    };
                    push_event(events, off, dropped);
                    now.clip &= !bit(pitch);
                    song = true;
                }
            }
        }
        if let Some(waiting) = waiting {
            queue_live(events, waiting, &mut now, m, again, dropped);
        }
        match_controls(events, &moved, &mut now, again, dropped);
        match_held(events, held, &mut now, dropped);
        now.caught = (now.moved.pedal | now.moved.sostenuto) & 1 != 0 && (now.caught || song);
        events.sort_unstable_by_key(|e| e.order_key());
        if !*bypassed {
            *given = now;
        }
    }
    *expect = if play { end } else { i64::MIN };
    if *bypassed {
        if *instrument {
            l.fill(0.0);
            r.fill(0.0);
        } else if let Some(d) = dry.as_mut() {
            d.process(l, r);
        }
        return;
    }
    // an effect that arrived a moment ago is run through its fade
    let latency = h.latency_frames() as usize;
    let fading = !*instrument && fade.as_ref().is_some_and(|f| !f.settled_on(latency));
    if play && !hlanes.is_empty() {
        for (id, c) in hlanes.iter() {
            host_lane_points(*id, c, position + *lane_shift, m, pts);
        }
    }
    let host = HostBlock {
        position,
        playing: play,
        bpm,
        beat,
        events,
        params: pts,
        key: if own_key {
            Some((&key_buf.0[..m], &key_buf.1[..m]))
        } else {
            shared_key
        },
    };
    match fade.as_mut().filter(|_| fading) {
        Some(f) => {
            retire::run_faded(f, h.as_mut(), *instrument, rate, &host, (l, r));
        }
        None => h.process_hosted(l, r, &host),
    }
}

/// The program changes of a MIDI clip as timeline frames: only those inside the clip (`0 <= beat < length`) with a usable
/// beat, program 0..=127 and channel 1..=16 (0 = the track's).
/// The MIDI events of one clip for a Nebula Synth, on the timeline: note-on / note-off of every note that is audible
/// (the same clip-relative rules as the note renderer, so a note past the clip end is cut there), and the controllers the
/// synth reads (CC7, CC10, CC11, CC64, CC120, CC123 and pitch bend). Other controllers are not used by the synth.
pub(super) fn nebula_clip_events(
    c: &yamaar_model::Clip,
    bpm: f64,
    fs: f64,
    out: &mut Vec<NebulaEvent>,
) {
    for n in &c.notes {
        let Some(pn) = make_playback_note(
            c.start, c.length, n.start, n.length, n.pitch, n.velocity, bpm, fs,
        ) else {
            continue;
        };
        let velocity = (pn.velocity * 127.0).round().clamp(1.0, 127.0) as u8;
        let pitch = pn.pitch.clamp(0, 127) as u8;
        out.push(NebulaEvent {
            frame: pn.start_frame,
            kind: NebulaEventKind::NoteOn { pitch, velocity },
        });
        out.push(NebulaEvent {
            frame: pn.end_frame,
            kind: NebulaEventKind::NoteOff { pitch },
        });
    }
    for e in &c.controls {
        if !(e.beat.is_finite() && e.beat >= 0.0 && e.beat < c.length) {
            continue;
        }
        let frame = crate::recorder::session::beats_to_frames(c.start + e.beat, bpm, fs);
        let kind = if e.kind == yamaar_model::control_kind::CC
            && matches!(e.number, 7 | 10 | 11 | 64 | 120 | 123)
        {
            NebulaEventKind::Cc {
                number: e.number as u8,
                value: e.value.clamp(0, 127) as u8,
            }
        } else if e.kind == yamaar_model::control_kind::PITCH_BEND {
            NebulaEventKind::Bend(e.value.clamp(-8192, 8191) as i32)
        } else {
            continue;
        };
        out.push(NebulaEvent { frame, kind });
    }
}

pub(super) fn clip_programs(c: &yamaar_model::Clip, bpm: f64, fs: f64) -> Vec<ProgPoint> {
    c.programs
        .iter()
        .filter(|e| e.beat.is_finite() && e.beat >= 0.0 && e.beat < c.length)
        .map(|e| ProgPoint {
            frame: crate::recorder::session::beats_to_frames(c.start + e.beat, bpm, fs),
            channel: (e.channel > 0).then(|| (e.channel.clamp(1, 16) - 1) as u8),
            program: e.program.clamp(0, 127) as u8,
        })
        .collect()
}
