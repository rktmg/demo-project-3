//! Beat Station channels that play an instrument (ADR-0021). For the engine such a channel is an ordinary MIDI strip: its notes
//! and steps from every pattern clip become MIDI clips, its volume and pan are the strip's fader, and the strip plays into the
//! channel's Output (a Mixer Insert, a track, or the Master). One channel is one instrument, whichever patterns use it.
//!
//! The strips are render-only: they are made by [`expand`] on a copy of the project, never stored and never shown as tracks.

use crate::ids::ChannelId;
use crate::rack::{step_beat, Channel, NoteRec, Output, Pattern, Rack, STEP_BEATS};
use crate::{Clip, ClipKind, Effect, EffectKind, Note, Project, Track, TrackKind};

/// The strip ids start here, far above any track id and any Insert's strip id.
const BASE: i64 = 1 << 41;

/// The `source` of a channel that plays the built-in synth.
pub const SYNTH: &str = "synth";

/// The `source` of a channel that plays a hosted instrument plug-in. The plug-in is an effect record under the channel's key
/// `instrument`: the same record, with its settings, that a MIDI track's plug-in has.
pub const PLUGIN: &str = "plugin";
const INSTRUMENT: &str = "instrument";

/// True for the `source` of a channel that is played as an instrument strip, not by the drum and sample player.
pub fn is_instrument(source: &str) -> bool {
    source == SYNTH || source == PLUGIN
}

/// The hosted instrument of a channel.
pub fn plugin_of(c: &Channel) -> Option<Effect> {
    let e = Effect::from_value(c.raw.get(INSTRUMENT)?)?;
    (c.source == PLUGIN && e.kind == EffectKind::Plugin).then_some(e)
}

/// Every channel that plays a hosted instrument: (the engine's strip id, the plug-in).
pub fn plugins(p: &Project) -> Vec<(i64, Effect)> {
    let Some(rack) = Rack::read(&p.raw) else {
        return Vec::new();
    };
    let of = |c: &Channel| Some((strip_id(c.id), plugin_of(c)?));
    rack.channels.iter().filter_map(of).collect()
}

/// Lets `change` update the plug-in of every such channel (its settings, before the project is saved).
pub fn update_plugins(p: &mut Project, mut change: impl FnMut(i64, &mut Effect)) {
    let Some(mut rack) = Rack::read(&p.raw) else {
        return;
    };
    let mut changed = false;
    for c in &mut rack.channels {
        let Some(mut e) = plugin_of(c) else {
            continue;
        };
        let before = e.clone();
        change(strip_id(c.id), &mut e);
        if e != before {
            c.raw.set(INSTRUMENT, e.to_value());
            changed = true;
        }
    }
    if changed {
        rack.write(&mut p.raw);
    }
}

/// Adds a channel that plays the hosted instrument `plugin`; it has the plug-in's name.
pub fn add_plugin_channel(
    p: &mut Project,
    plugin: &Effect,
    colour: u32,
) -> Result<ChannelId, String> {
    if plugin.kind != EffectKind::Plugin {
        return Err("This is not an instrument plug-in.".into());
    }
    let id = crate::rack::add_channel(p, &plugin.name, PLUGIN, colour, None)?;
    let mut rack = Rack::read(&p.raw).ok_or("The project has no Channel Rack.")?;
    if let Some(c) = rack.channels.iter_mut().find(|c| c.id == id) {
        c.raw.set(INSTRUMENT, plugin.to_value());
    }
    rack.write(&mut p.raw);
    Ok(id)
}

pub fn strip_id(channel: ChannelId) -> i64 {
    BASE + channel.get()
}

/// True for the id of a strip made by [`expand`]. The engine lets such a strip play into any other strip.
pub fn is_instrument_strip(track_id: i64) -> bool {
    track_id > BASE
}

/// The effect that makes a channel's sound; `None` for a drum or a sample, which the engine plays itself.
fn instrument(c: &Channel) -> Option<Effect> {
    if c.source == SYNTH {
        return Some(Effect::new(strip_id(c.id), EffectKind::Synth, Vec::new()));
    }
    plugin_of(c)
}

/// True when a channel is heard: not muted, and soloed when any channel is.
fn audible(rack: &Rack, c: &Channel) -> bool {
    !c.mute && (c.solo || !rack.channels.iter().any(|x| x.solo))
}

/// What channel `c` plays in one pass of `pat`: its notes there, else its active steps at the channel's root note.
fn events(pat: &Pattern, c: &Channel) -> Vec<NoteRec> {
    let beats = pat.steps as f64 * STEP_BEATS;
    let set = pat.note_sets.iter().find(|s| s.channel == c.id);
    if let Some(s) = set.filter(|s| !s.notes.is_empty()) {
        let inside = |n: &&NoteRec| n.start >= 0.0 && n.start < beats;
        return s.notes.iter().filter(inside).copied().collect();
    }
    let root = crate::raw::get_i64(&c.raw, "rootNote", 60).clamp(0, 127);
    let row = pat.rows.iter().find(|r| r.channel == c.id);
    row.into_iter()
        .flat_map(|r| &r.steps)
        .filter(|s| s.on && s.index < pat.steps)
        .map(|s| NoteRec {
            pitch: root,
            velocity: s.velocity,
            start: step_beat(s.index, pat.swing()),
            length: STEP_BEATS,
        })
        .collect()
}

/// The MIDI clip channel `c` plays for pattern clip `clip`; `None` when it plays nothing there.
fn midi_clip(clip: &Clip, pat: &Pattern, c: &Channel, id: i64) -> Option<Clip> {
    let beats = pat.steps as f64 * STEP_BEATS;
    let one = events(pat, c);
    let fits = clip.length > 0.0 && clip.length.is_finite() && clip.start.is_finite();
    if one.is_empty() || !fits || beats <= 0.0 {
        return None;
    }
    let offset = crate::raw::get_f64(&clip.raw, "patternOffset", 0.0);
    let mut out = Clip::new_audio(id, strip_id(c.id), "", clip.start, clip.length);
    out.kind = ClipKind::Midi;
    out.beat_lab_lane = clip.beat_lab_lane; // the lane's Mute and Solo apply to it
    let mut notes = Vec::new();
    let mut pass = -offset.rem_euclid(beats);
    while pass < clip.length - 1e-9 {
        for n in &one {
            let start = pass + n.start;
            if start >= -1e-9 && start < clip.length - 1e-9 {
                notes.push(Note {
                    id: notes.len() as i64 + 1,
                    pitch: n.pitch,
                    velocity: n.velocity as f64,
                    start: start.max(0.0),
                    length: n.length,
                    raw: Default::default(),
                });
            }
        }
        pass += beats;
    }
    out.notes = notes.into();
    (!out.notes.is_empty()).then_some(out)
}

/// Puts the strip of channel `c`, with the effect that makes its sound, before the Master.
fn add_strip(out: &mut Project, c: &Channel, sound: Effect) {
    let mut t = Track::new(strip_id(c.id), &c.name, TrackKind::Midi);
    t.volume = c.volume;
    t.pan = c.pan;
    t.effects.push(sound);
    let into = match c.output {
        Output::Insert(n) => out
            .tracks
            .iter()
            .find(|t| t.insert_number == n.get())
            .map(|t| t.id),
        Output::Track(id) => out.track(id.get()).map(|t| t.id),
        Output::Master => None,
    };
    t.parent_id = into.unwrap_or(-1);
    let master = out.tracks.iter().position(|t| t.kind == TrackKind::Master);
    out.tracks.insert(master.unwrap_or(out.tracks.len()), t);
}

/// Makes sure that instrument channel `id` has its strip in `out`, a routed copy of the project, for the live keyboard: a channel
/// without a note in the song has none. Returns the id of a strip made here.
pub fn add_live_strip(out: &mut Project, id: ChannelId) -> Option<i64> {
    let rack = Rack::read(&out.raw)?;
    let c = rack.channels.iter().find(|c| c.id == id)?;
    if out.track(strip_id(id)).is_some() || !audible(&rack, c) {
        return None;
    }
    add_strip(out, c, instrument(c)?);
    Some(strip_id(id))
}

/// Adds the instrument strips to `out`, a copy of the project in which every Insert in use already has its strip
/// (`inserts::route_inserts`). True when any was added.
pub fn expand(out: &mut Project) -> bool {
    let Some(rack) = Rack::read(&out.raw) else {
        return false;
    };
    let mut added = false;
    for (c, sound) in rack
        .channels
        .iter()
        .filter(|c| audible(&rack, c))
        .filter_map(|c| Some((c, instrument(c)?)))
    {
        let mut next = strip_id(c.id) << 10;
        let clips: Vec<Clip> = out
            .clips
            .iter()
            .filter(|k| k.kind == ClipKind::Pattern)
            // the Mute of a pattern track silences the pattern clips on it
            .filter(|k| !out.track(k.track_id).is_some_and(|t| t.mute))
            .filter_map(|k| {
                let id = crate::raw::get_i64(&k.raw, "patternId", -1);
                let pat = rack.patterns.iter().find(|p| p.id.get() == id)?;
                next += 1;
                midi_clip(k, pat, c, next)
            })
            .collect();
        if clips.is_empty() {
            continue;
        }
        add_strip(out, c, sound);
        out.clips.extend(clips);
        added = true;
    }
    added
}
