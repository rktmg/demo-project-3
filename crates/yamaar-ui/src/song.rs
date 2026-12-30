//! What the view shows of the project and never edits itself: the tempo track, the curves of the automation clips, the take groups, the
//! learned MIDI knobs and the clips without a track. Typed commands change them; [`SongView::of`] reads them again whenever the project changed.

use std::collections::HashMap;
use yamaar_model::autoclip;
use yamaar_model::fx::{self, AutoPoint, AutoTarget};
use yamaar_model::midimap::{self, Knob};
use yamaar_model::takes::{self, TakeGroup};
use yamaar_model::tempo::Clock;
use yamaar_model::unassigned::{self, Unassigned};
use yamaar_model::{ClipKind, Project};

/// `ArrClip::pattern` of an automation clip (a pattern's id is positive, 0 is a clip without one).
pub const AUTOMATION: i64 = -1;

/// The curve of an automation clip.
#[derive(Clone, Debug, PartialEq)]
pub struct AutoClipView {
    /// In beats from the start of the clip's content.
    pub points: Vec<AutoPoint>,
    /// `None`: the control was deleted, the clip does nothing.
    pub target: Option<AutoTarget>,
}

#[derive(Clone, Debug)]
pub struct SongView {
    /// Turns beats into time. Without an open project it is only valid through [`crate::studio::StudioState::clock`].
    pub clock: Clock,
    pub auto_clips: HashMap<i64, AutoClipView>,
    pub takes: Vec<TakeGroup>,
    pub knobs: Vec<(Knob, AutoTarget)>,
    /// The clips without a track, those of one deleted track together.
    pub unassigned: Vec<Unassigned>,
}

impl Default for SongView {
    fn default() -> Self {
        SongView {
            clock: Clock::constant(120.0),
            auto_clips: HashMap::new(),
            takes: Vec::new(),
            knobs: Vec::new(),
            unassigned: Vec::new(),
        }
    }
}

impl SongView {
    pub fn of(p: &Project) -> SongView {
        let clips = p.clips.iter().filter(|c| c.kind == ClipKind::Automation);
        let view = |c: &yamaar_model::Clip| {
            let target = autoclip::target_of(c).filter(|t| fx::lane_points(p, *t).is_some());
            let points = autoclip::points_of(c);
            (c.id, AutoClipView { points, target })
        };
        SongView {
            clock: Clock::of(p),
            auto_clips: clips.map(view).collect(),
            takes: takes::groups(p),
            knobs: midimap::all(p),
            unassigned: unassigned::list(p),
        }
    }

    pub fn group_of_clip(&self, p: &Project, clip: i64) -> Option<&TakeGroup> {
        let c = p.clips.iter().find(|c| c.id == clip)?;
        let id = takes::group_of(c)?;
        self.takes.iter().find(|g| g.id == id)
    }
}
