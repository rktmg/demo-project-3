//! Level meters, plug-in meters / spectra and the playhead, fed by the host each frame.

use super::*;

impl StudioApp {
    pub fn set_output_peaks(&mut self, l: f32, r: f32, dt: f32) -> bool {
        let st = &mut self.studio;
        let mut m = MeterState {
            level: st.meter,
            hold: st.meter_hold,
            clip: st.meter_clip,
        };
        let changed = m.feed(l, r, dt, st.header.playing);
        (st.meter, st.meter_hold, st.meter_clip) = (m.level, m.hold, m.clip);
        changed | st.header.feed_master_meter(l, r, dt)
    }

    /// Feeds the engine's post-fader track peaks (track id, left, right; linear, since the last call) into the mixer
    /// strip meters. Tracks the engine no longer reports decay to silence. True if any meter changed.
    pub fn set_track_peaks(&mut self, peaks: &[(i64, f32, f32)], dt: f32) -> bool {
        let playing = self.studio.header.playing;
        let mut changed = false;
        let mut ids: Vec<i64> = self.studio.tracks.iter().map(|t| t.id).collect();
        // stand-alone Insert strips are render-only engine tracks at ids from `virtual_base` up: they are metered too
        let base = self.studio.inserts.virtual_base;
        if base > 0 {
            let seen: Vec<i64> = peaks
                .iter()
                .map(|p| p.0)
                .chain(self.studio.track_meters.keys().copied())
                .filter(|id| *id >= base)
                .collect();
            for id in seen {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        self.studio.track_meters.retain(|id, _| ids.contains(id));
        for id in ids {
            let (l, r) = peaks
                .iter()
                .find(|p| p.0 == id)
                .map_or((0.0, 0.0), |p| (p.1, p.2));
            let m = self.studio.track_meters.entry(id).or_default();
            changed |= m.feed(l, r, dt, playing);
        }
        changed
    }

    /// Feeds the engine's effect meters (track id, insert index, input peak, output peak, gain reduction dB; linear
    /// peaks since the last call). Effects the engine no longer reports fall back to silence. True if any changed.
    pub fn set_fx_peaks(&mut self, peaks: &[(i64, usize, f32, f32, f32)], dt: f32) -> bool {
        let mut changed = false;
        let live: Vec<(i64, usize)> = self
            .studio
            .tracks
            .iter()
            .flat_map(|t| (0..t.lane.inserts.len()).map(move |i| (t.id, i)))
            .collect();
        self.studio.fx_meters.retain(|k, _| live.contains(k));
        for key in live {
            let (i, o, g) = peaks
                .iter()
                .find(|p| (p.0, p.1) == key)
                .map_or((0.0, 0.0, 0.0), |p| (p.2, p.3, p.4));
            changed |= self
                .studio
                .fx_meters
                .entry(key)
                .or_default()
                .feed(i, o, g, dt);
        }
        changed
    }

    /// Feeds the engine's effect spectra (track id, insert index, bands 0..1). Effects the engine no longer reports lose
    /// theirs. True if anything changed.
    pub fn set_fx_spectra(&mut self, spectra: &[(i64, usize, Vec<f32>)]) -> bool {
        let before = self.studio.fx_spectra.clone();
        self.studio.fx_spectra = spectra
            .iter()
            .map(|(t, i, b)| ((*t, *i), b.clone()))
            .collect();
        before != self.studio.fx_spectra
    }

    pub fn set_playhead(&mut self, beats: f64, playing: bool) -> bool {
        let st = &mut self.studio;
        let changed = (st.view.playhead_beats - beats).abs() > 1e-6 || st.header.playing != playing;
        st.view.playhead_beats = beats;
        st.header.playing = playing;
        if !playing {
            st.header.recording = false;
        }
        if changed {
            st.refresh_position();
        }
        if changed {
            self.piano_follow();
        }
        changed
    }
}
