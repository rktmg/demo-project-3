//! Disk-streamed clips: parking, loop range, readiness and health; resetting effect state.

use super::*;

impl<'a> Renderer<'a> {
    /// Position every streamed clip for a playhead at `position` (frames) without playing: idempotent, atomics only, no
    /// allocation. The live engine calls it every callback while the transport is stopped or paused, and the control thread
    /// calls it on a rebuilt renderer before handing it over.
    pub fn park_streams(&mut self, position: i64) {
        let lp = self.loop_range;
        for strip in self.strips.iter() {
            for c in &strip.clips {
                if let Some(k) = c.stream {
                    let st = &mut self.streams[k];
                    let total = st.total_frames() as i64;
                    st.park(stream_idle_target(c, position, total, lp));
                }
            }
        }
    }

    /// Tell the renderer about the transport loop (`None` = off). A streamed clip that spans the whole loop then wraps inside
    /// its stream, so the audio thread never waits for the disk at the loop point. Atomics only; a no-op when unchanged.
    pub fn set_loop(&mut self, range: Option<(i64, i64)>) {
        let range = range.filter(|&(a, b)| b > a && a >= 0);
        if range == self.loop_range {
            return;
        }
        self.loop_range = range;
        for strip in self.strips.iter() {
            for c in &strip.clips {
                let Some(k) = c.stream else { continue };
                let st = &mut self.streams[k];
                let wrap = range.and_then(|(l0, l1)| {
                    let covers = c.start_frame <= l0 && c.start_frame + c.frames >= l1;
                    let origin = c.start_frame - c.source_offset_frames;
                    let (from, to) = (l1 - origin, l0 - origin);
                    (covers && to >= 0 && to < from && from <= st.total_frames() as i64)
                        .then_some((from as usize, to as usize))
                });
                st.set_wrap(wrap);
            }
        }
    }

    /// Number of clips played from disk by this renderer.
    pub fn streamed_clips(&self) -> usize {
        self.streams.len()
    }

    /// True when every streamed clip has `frames` frames buffered at its current position (or its file ends sooner, or has
    /// failed). Control thread only; the transport waits on this after a jump, off the audio thread.
    pub fn streams_ready(&mut self, frames: usize) -> bool {
        self.streams.iter_mut().all(|s| s.ready(frames))
    }

    /// Total underrun count over all streamed clips, and the first stream error, if any.
    pub fn stream_health(&self) -> (u64, Option<String>) {
        (
            self.streams.iter().map(|s| s.underruns()).sum(),
            self.streams.iter().find_map(|s| s.error()),
        )
    }

    /// Silence every effect's internal state (after a seek / stop / pause). No allocation.
    pub fn reset_effects(&mut self) {
        for s in self.strips.iter_mut() {
            for unit in s.retiring.iter_mut() {
                unit.slot.proc.reset();
                if let Some(f) = unit.slot.fade.as_mut() {
                    f.settle();
                }
            }
            for slot in s.fx.iter_mut() {
                if let Some(f) = slot.fade.as_mut() {
                    f.settle();
                }
                // (a reset would cut what the player holds: a stop or a jump is not the end of a key press. The notes of
                // the clips are ended one by one in the next block.)
                if !(slot.instrument && slot.given.by_player()) {
                    slot.proc.reset();
                    // (not knowing what it holds is not ended by a reset, which may keep the pedals and the wheel)
                    slot.given = Given {
                        unknown: slot.given.unknown,
                        ..Given::default()
                    };
                }
                if let Some(d) = slot.dry.as_mut() {
                    d.clear();
                }
                if let Some(d) = slot.key_delay.as_mut() {
                    d.clear();
                }
                slot.expect = i64::MIN;
            }
            if let Some(d) = s.main_delay.as_mut() {
                d.clear();
            }
            for sp in s.sends.iter_mut() {
                if let Some(d) = sp.delay.as_mut() {
                    d.clear();
                }
            }
        }
        for s in &mut self.live {
            if let Plays::Hosted { waiting, .. } = &mut s.plays {
                waiting.clear();
            }
        }
    }
}
