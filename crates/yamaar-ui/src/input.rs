//! Platform-independent input events. A window back-end (or a test) translates native events into these.

use yamaar_gfx::Point;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    /// Command (macOS) / Windows key.
    pub meta: bool,
}
impl Modifiers {
    pub const NONE: Modifiers = Modifiers {
        shift: false,
        ctrl: false,
        alt: false,
        meta: false,
    };
    /// Ctrl on Windows/Linux, Command on macOS: the "shortcut" modifier.
    pub fn command(&self) -> bool {
        self.ctrl || self.meta
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Backspace,
    Delete,
    Enter,
    Escape,
    Tab,
    Space,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    F(u8),
    /// Base (unshifted, lower-case) character of a printable key.
    Char(char),
    Unknown,
}

/// Mouse cursor shapes a widget can request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Cursor {
    #[default]
    Arrow,
    Hand,
    IBeam,
    ResizeH,
    ResizeV,
    Move,
    NotAllowed,
    /// Crosshair (JUCE's `CrosshairCursor`: the Knife/Pencil arrangement tools, the Piano Roll's Draw/Chord tools).
    Crosshair,
}

/// Events delivered to [`crate::Ui::handle_event`]; coordinates are logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    MouseMove {
        pos: Point,
    },
    MouseDown {
        pos: Point,
        button: MouseButton,
    },
    MouseUp {
        pos: Point,
        button: MouseButton,
    },
    /// Scroll wheel / trackpad in "notches": positive `dy` scrolls down (towards the end of the content).
    Wheel {
        pos: Point,
        dx: f32,
        dy: f32,
    },
    KeyDown {
        key: Key,
        mods: Modifiers,
    },
    KeyUp {
        key: Key,
        mods: Modifiers,
    },
    /// Text produced by the keyboard (already layout/IME translated).
    Text(char),
    MouseLeave,
    WindowFocus(bool),
}
