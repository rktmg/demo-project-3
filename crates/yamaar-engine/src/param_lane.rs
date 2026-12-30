//! P2 parameter lane: the plain mixer values of a project — fader, pan, send level and built-in effect parameters — in
//! the form a running renderer uses them. When an edit changes only these (structure, mute and solo stay; see
//! [`crate::offline::lane_fingerprint`]), the control thread sends a [`MixValues`] to the audio thread instead of building
//! a new renderer, and [`crate::Renderer::apply_mix`] writes them in place: gains ramp, effect parameters glide.
//! Hosted plug-in parameters are not part of it (the renderer does not keep them; the plug-in does).

use crate::offline::{effect_params, lane_fingerprint, mixer_gains, send_factor};
use yamaar_model::{MixerGains, Project};

/// The mixer values of one project. Built on the control thread (allocates); read by the audio thread (no allocation).
#[derive(Clone, Debug, PartialEq)]
pub struct MixValues {
    pub(crate) fingerprint: u64,
    pub(crate) strips: Vec<StripValues>,
}

/// One track's values, found by track id.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StripValues {
    pub(crate) id: i64,
    pub(crate) gains: MixerGains,
    /// Fader (0..2) and pan as the automation reads them.
    pub(crate) volume: f32,
    pub(crate) pan: f32,
    /// (send id, level): the level the renderer plays, i.e. the stored level times 1 when the send is heard, else 0.
    pub(crate) sends: Vec<(i64, f32)>,
    /// (effect id, normalised parameters) of every effect with a built-in parameter table.
    pub(crate) fx: Vec<(i64, Vec<f32>)>,
}

impl MixValues {
    /// The values of `project`, as a renderer built from it would have them. The project is routed through its Mixer
    /// Inserts first, like the renderer's build does, so ids and gains are those of the strips.
    pub fn of(project: &Project) -> MixValues {
        let fingerprint = lane_fingerprint(project);
        let routed = yamaar_model::inserts::route_inserts(project);
        let p = routed.as_ref().unwrap_or(project);
        let (gains, _) = mixer_gains(p);
        let strips = p
            .tracks
            .iter()
            .zip(&gains)
            .map(|(t, g)| StripValues {
                id: t.id,
                gains: *g,
                volume: (t.volume as f32).clamp(0.0, 2.0),
                pan: t.pan as f32,
                sends: t
                    .sends
                    .iter()
                    .map(|s| (s.id, send_factor(s, g) * s.level as f32))
                    .collect(),
                fx: t
                    .effects
                    .iter()
                    .filter_map(|e| effect_params(e).map(|p| (e.id, p)))
                    .collect(),
            })
            .collect();
        MixValues {
            fingerprint,
            strips,
        }
    }

    /// [`crate::offline::lane_fingerprint`] of the project the values were taken from.
    pub fn fingerprint(&self) -> u64 {
        self.fingerprint
    }
}
