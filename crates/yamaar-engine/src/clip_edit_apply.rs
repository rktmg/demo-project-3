//! Applies a region edit of the Audio Editor to a project audio clip: the clip's `audioEdit` is created if it has none (the clip
//! plays `[sourceOffsetSeconds, +length)` of its file), the operation of [`crate::clip_edit_region`] runs on it, the result is
//! written back and the clip's length follows the new assembled length. Times are assembled seconds of the clip.
//! The clip's start on the timeline stays where it is for every operation (the original's editor behaviour for this is
//! UNVERIFIED: only the segment arithmetic is compared with JUCE v12).
use crate::clip_edit::ClipEdit;
use crate::clip_edit_region::{make_clip_edit, Segment};
use yamaar_model::{Clip, ClipKind};

#[derive(Clone, Debug)]
pub enum RegionOp {
    /// Remove `[from, to)`; the rest closes up.
    Delete(f64, f64),
    /// Keep only `[from, to)`.
    Crop(f64, f64),
    Reverse(bool),
    /// Insert pieces (from `copy`) at assembled second `at`.
    Insert(f64, Vec<Segment>),
}

/// The clip's current edit, or the identity edit for a clip without one.
pub fn clip_edit_of(clip: &Clip, file_duration: f64, bpm: f64) -> ClipEdit {
    ClipEdit::from_clip_raw(&clip.raw).unwrap_or_else(|| {
        make_clip_edit(
            clip.source_offset_seconds,
            clip.length * 60.0 / bpm.max(1.0),
            file_duration,
        )
    })
}

/// The first edit of a clip holds the part of the file the clip plays ([`clip_edit_of`]): the clip then starts at the beginning of
/// the edited audio. Its old offset into the file would be skipped a second time.
fn start_at_the_edit(clip: &mut Clip) {
    if ClipEdit::from_clip_raw(&clip.raw).is_none() {
        clip.source_offset_seconds = 0.0;
    }
}

/// The pieces of `[from, to)` for a later `Insert` (copy).
pub fn copy_region(clip: &Clip, file_duration: f64, bpm: f64, from: f64, to: f64) -> Vec<Segment> {
    clip_edit_of(clip, file_duration, bpm).copy_range(from, to)
}

/// Returns false (clip untouched) for a non-audio clip, a missing file length, or an operation that changes nothing.
pub fn apply_region_op(clip: &mut Clip, file_duration: f64, bpm: f64, op: &RegionOp) -> bool {
    if clip.kind != ClipKind::Audio || !(file_duration > 0.0) {
        return false;
    }
    let before = clip_edit_of(clip, file_duration, bpm);
    let mut e = before.clone();
    match op {
        RegionOp::Delete(a, b) => e.remove_range(*a, *b),
        RegionOp::Crop(a, b) => e.crop_to(*a, *b),
        RegionOp::Reverse(on) => e.set_reverse(*on),
        RegionOp::Insert(at, p) => e.insert_segments(*at, p),
    }
    e.sanitize(file_duration);
    if e.segments.is_empty() || e == before {
        return false;
    }
    let seconds = e.output_length(bpm);
    start_at_the_edit(clip);
    e.write_to_clip_raw(&mut clip.raw);
    clip.length = seconds * bpm / 60.0;
    true
}

/// `MockProject::editClipAudio` of the original: starts from the clip's edit (or the identity edit), runs `change`, sanitises,
/// refuses an edit that leaves no audio or changes nothing. `length_follows` sets the clip's length to the edit's output
/// length (at least 1/16 beat); otherwise the length stays. Returns the new edit and the new length in beats.
pub fn edit_clip_audio(
    clip: &mut Clip,
    file_duration: f64,
    bpm: f64,
    length_follows: bool,
    change: impl FnOnce(&mut ClipEdit) -> bool,
) -> bool {
    if clip.kind != ClipKind::Audio || file_duration <= 0.0 || file_duration.is_nan() {
        return false;
    }
    let before = clip_edit_of(clip, file_duration, bpm);
    let mut e = before.clone();
    if !change(&mut e) {
        return false;
    }
    e.sanitize(file_duration);
    if e.segments.is_empty() {
        return false;
    }
    let had = ClipEdit::from_clip_raw(&clip.raw).is_some();
    if had && e == before {
        return false;
    }
    start_at_the_edit(clip);
    e.write_to_clip_raw(&mut clip.raw);
    if length_follows {
        clip.length = (e.output_length(bpm) * bpm / 60.0).max(0.0625);
    }
    true
}
