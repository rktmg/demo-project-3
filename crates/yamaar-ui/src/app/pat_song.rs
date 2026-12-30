//! The PAT / SONG switch (`CHANGES-BEATLAB-PAT-SONG.md`, `MockProject::setPatternMode`). SONG (the default) plays
//! the whole project. PAT plays the selected pattern in a loop and leaves the song where it was; Play / Pause / Stop and
//! the header Play button follow the mode. The mode is a runtime state: it is not saved and a project opens in SONG.
//! The host (`EngineBridge::set_pattern_mode`) swaps what the engine renders; this file owns the buttons and the state.

use super::*;

impl StudioApp {
    /// Switches to PAT (`true`) or SONG (`false`). Whatever played stops, so only one thing plays.
    pub fn set_pattern_mode(&mut self, on: bool) {
        if self.studio.pattern_mode == on {
            return;
        }
        let was_active = self.studio.header.playing || self.studio.header.recording;
        self.studio.header.playing = false;
        self.studio.header.recording = false;
        self.studio.pattern_mode = on;
        if on {
            match self.studio.rack.pattern().map(|p| p.id) {
                Some(id) => {
                    self.requests.push(TransportRequest::PatternMode(Some(id)));
                    self.pattern_sent = Some(id);
                }
                None => {
                    if was_active {
                        self.requests.push(TransportRequest::Pause);
                    }
                    self.pattern_sent = None;
                }
            }
            self.studio.status_message =
                "PAT on: Play plays the selected pattern in a loop.".into();
        } else {
            if self.pattern_sent.take().is_some() {
                self.requests.push(TransportRequest::PatternMode(None));
            }
            self.studio.status_message = "PAT off: Play plays the song.".into();
        }
    }

    /// The transport Play / Pause toggle (the header button, the Space key and the Beat Station's Play button). In PAT
    /// mode it starts the selected pattern (or says why it cannot); otherwise it is the song's Play / Pause.
    pub(super) fn toggle_play(&mut self) {
        if self.studio.pattern_mode && !self.studio.header.playing {
            let Some(id) = self.studio.rack.pattern().map(|p| p.id) else {
                self.studio.status_message = "Create or select a pattern first.".into();
                return;
            };
            if self.studio.rack.channels.is_empty() {
                self.studio.status_message = "The pattern has no channels.".into();
                return;
            }
            if self.pattern_sent != Some(id) {
                self.requests.push(TransportRequest::PatternMode(Some(id)));
                self.pattern_sent = Some(id);
            }
        }
        let st = &mut self.studio;
        st.header.playing = !st.header.playing;
        if !st.header.playing {
            st.header.recording = false;
        }
        self.requests.push(if st.header.playing {
            TransportRequest::Play
        } else {
            TransportRequest::Pause
        });
    }

    /// The engine's playing state while PAT mode is on; the song playhead is not moved by the pattern. True if it changed.
    pub fn set_pattern_playing(&mut self, playing: bool) -> bool {
        let changed = self.studio.header.playing != playing;
        self.studio.header.playing = playing;
        if !playing {
            self.studio.header.recording = false;
        }
        changed
    }
}
