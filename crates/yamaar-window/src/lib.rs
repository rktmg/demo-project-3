//! yamaar-window — native window creation, events, DPI scaling and frame presentation, one back-end per OS.
//!
//! STATUS (Checkpoint 06):
//! * Linux/X11 — IMPLEMENTED; tested under Xvfb (window creation, resize, present, synthetic mouse/keyboard events, HiDPI override).
//!   X11 is loaded at run time (`dlopen("libX11.so.6")`); there is no build-time dependency. No Wayland-native back-end (XWayland works).
//! * Windows (Win32) — IMPLEMENTED; built with MinGW and run UNDER WINE ONLY (window, resize, present, mouse and keyboard through
//!   `yamaar-gui --selftest`, file dialogs), never on Windows itself.
//! * macOS (Cocoa through the Objective-C runtime) — WRITTEN, TYPE-CHECKED on Linux only (`--features check-foreign-backends`), NEVER
//!   LINKED OR RUN. Treat as unverified until built there.
//!
//! The crate has no dependencies. Mouse positions are reported in *physical* pixels; divide by [`Window::scale_factor`].
#![deny(unsafe_code)]

use std::fmt;
use std::time::Duration;

#[cfg(any(
    all(feature = "native", target_os = "macos"),
    feature = "check-foreign-backends"
))]
pub mod cocoa;
pub mod sizing;
#[cfg(any(
    all(feature = "native", target_os = "windows"),
    feature = "check-foreign-backends"
))]
pub mod win32;
#[cfg(any(
    all(feature = "native", target_os = "windows"),
    feature = "check-foreign-backends"
))]
pub mod win32_dialog;
#[cfg(all(feature = "native", unix, not(target_os = "macos")))]
pub mod x11;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    pub meta: bool,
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

/// The edge or corner a window is resized from (`Window::begin_resize`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeEdge {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CursorIcon {
    #[default]
    Arrow,
    Hand,
    IBeam,
    ResizeH,
    ResizeV,
    Move,
    NotAllowed,
    /// Diagonal resize, top-left to bottom-right (the cursor over the top-left and bottom-right window corners).
    ResizeNwSe,
    /// Diagonal resize, top-right to bottom-left.
    ResizeNeSw,
    /// Crosshair (JUCE's `CrosshairCursor`: the Knife/Pencil arrangement tools, the Piano Roll's Draw/Chord tools).
    Crosshair,
}

/// Events produced by a window. Positions and sizes are physical pixels (client area).
#[derive(Clone, Debug, PartialEq)]
pub enum WindowEvent {
    Resized {
        width: u32,
        height: u32,
    },
    ScaleChanged {
        scale: f32,
    },
    CloseRequested,
    /// The window contents were damaged and should be redrawn.
    Expose,
    MouseMove {
        x: f32,
        y: f32,
    },
    MouseDown {
        x: f32,
        y: f32,
        button: MouseButton,
        /// Modifier keys held at the press.
        mods: Modifiers,
    },
    MouseUp {
        x: f32,
        y: f32,
        button: MouseButton,
    },
    /// Wheel notches; positive `dy` = scroll down.
    Wheel {
        x: f32,
        y: f32,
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
    Text(char),
    MouseLeave,
    Focus(bool),
}

#[derive(Clone, Debug)]
pub struct WindowConfig {
    pub title: String,
    /// Initial client size in *logical* pixels.
    pub width: u32,
    pub height: u32,
    /// Minimum client size in logical pixels.
    pub min_width: u32,
    pub min_height: u32,
    pub resizable: bool,
    /// Override the detected display scale factor (also read from the `YAMAAR_SCALE` environment variable).
    pub scale_override: Option<f32>,
    /// Fixed-design interfaces: keep the client area at this width : height ratio while the user resizes
    /// (honoured on macOS; other back-ends letterbox in the application instead).
    pub aspect: Option<(u32, u32)>,
    /// Open at the requested size, but no larger than the usable screen area (honoured on macOS).
    pub fit_to_screen: bool,
    /// Draw no operating-system title bar: the application draws its own title row (with the window controls) and starts
    /// moves and edge resizes with `Window::begin_move` / `begin_resize`. Honoured only where
    /// `Window::custom_titlebar_active` says so; elsewhere the native frame stays.
    pub custom_titlebar: bool,
}

impl Default for WindowConfig {
    fn default() -> Self {
        WindowConfig {
            title: "YamAarStudio".into(),
            width: 1280,
            height: 800,
            min_width: 640,
            min_height: 400,
            resizable: true,
            scale_override: None,
            aspect: None,
            fit_to_screen: false,
            custom_titlebar: false,
        }
    }
}

#[derive(Debug)]
pub enum WindowError {
    /// The window system (or one of its libraries) is not available (for example no `DISPLAY`).
    Unavailable(String),
    Failed(String),
    Unsupported(&'static str),
    /// An error with the operation that was running: `[category] subsystem (platform): operation: cause`.
    Context(Box<ErrorContext>),
}

/// Where an error happened (`WindowError::Context`).
#[derive(Debug)]
pub struct ErrorContext {
    pub subsystem: &'static str,
    pub platform: &'static str,
    pub operation: &'static str,
    pub source: WindowError,
}

impl WindowError {
    /// `unavailable` / `failed` / `unsupported` - the kind of failure, looking through any context.
    pub fn category(&self) -> &'static str {
        match self {
            WindowError::Unavailable(_) => "unavailable",
            WindowError::Failed(_) => "failed",
            WindowError::Unsupported(_) => "unsupported",
            WindowError::Context(c) => c.source.category(),
        }
    }

    /// Adds the operation that failed and the platform back-end, e.g. `err.in_op("open window")`.
    pub fn in_op(self, operation: &'static str) -> WindowError {
        WindowError::Context(Box::new(ErrorContext {
            subsystem: "window",
            platform: PLATFORM,
            operation,
            source: self,
        }))
    }
}

/// Name of the native back-end compiled into this build.
pub const PLATFORM: &str = if cfg!(target_os = "windows") {
    "win32"
} else if cfg!(target_os = "macos") {
    "cocoa"
} else if cfg!(unix) {
    "x11"
} else {
    "none"
};

impl fmt::Display for WindowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WindowError::Unavailable(s) => write!(f, "window system unavailable: {s}"),
            WindowError::Failed(s) => write!(f, "window error: {s}"),
            WindowError::Unsupported(s) => write!(f, "unsupported: {s}"),
            WindowError::Context(c) => write!(
                f,
                "[{}] {} ({}): {}: {}",
                c.source.category(),
                c.subsystem,
                c.platform,
                c.operation,
                c.source
            ),
        }
    }
}
impl std::error::Error for WindowError {}

/// Input to synthesise (tests and scripted self-checks). The X11 and Win32 back-ends implement it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Synthetic {
    MouseMove {
        x: i32,
        y: i32,
    },
    MouseDown {
        x: i32,
        y: i32,
        button: MouseButton,
    },
    MouseUp {
        x: i32,
        y: i32,
        button: MouseButton,
    },
    /// A key identified by its (lower-case) character or one of the named keys.
    KeyDown {
        key: Key,
        mods: Modifiers,
    },
    KeyUp {
        key: Key,
        mods: Modifiers,
    },
}

/// A frame rendered by a live-resize callback.
pub struct LiveFrame {
    /// Premultiplied `0xAARRGGBB`, `width * height` pixels.
    pub pixels: Vec<u32>,
    pub width: u32,
    pub height: u32,
}

/// Redraw callback for back-ends whose OS runs its own modal loop while the user drags a window edge (macOS): it receives the new
/// client size (physical pixels) and the display scale, and returns the frame to show right now. Other back-ends never call it.
pub type LiveRedraw<'a> = dyn FnMut(u32, u32, f32) -> Option<LiveFrame> + 'a;

/// The platform-specific part of a window.
pub trait Backend {
    fn size(&self) -> (u32, u32);
    fn scale_factor(&self) -> f32;
    fn poll_events(&mut self, out: &mut Vec<WindowEvent>);
    /// Block until at least one event arrives or `timeout` passes (`None` = no limit), then poll.
    fn wait_events(&mut self, out: &mut Vec<WindowEvent>, timeout: Option<Duration>);
    /// Like `wait_events` (`Some`) / `poll_events` (`None`), but `redraw` may be called *during* an OS modal resize loop so the
    /// content follows the dragged edge. The default ignores `redraw` (X11 and Win32 deliver `Resized` while dragging).
    fn events_live(
        &mut self,
        out: &mut Vec<WindowEvent>,
        wait: Option<Duration>,
        _redraw: &mut LiveRedraw<'_>,
    ) {
        match wait {
            Some(d) => self.wait_events(out, Some(d)),
            None => self.poll_events(out),
        }
    }
    /// Copy `pixels` (`width*height`, premultiplied `0xAARRGGBB`) to the window. `dirty` = `(x0, y0, x1, y1)`.
    fn present(
        &mut self,
        pixels: &[u32],
        width: u32,
        height: u32,
        dirty: Option<(i32, i32, i32, i32)>,
    );
    fn set_cursor(&mut self, c: CursorIcon);
    fn set_title(&mut self, title: &str);
    /// Client-area origin in screen pixels (physical). Back-ends that cannot tell say so.
    fn position(&self) -> Result<(i32, i32), WindowError> {
        Err(WindowError::Unsupported(
            "window position is not available on this back-end",
        ))
    }
    /// Move the window so its origin is at `(x, y)` in screen pixels (physical).
    fn set_position(&mut self, _x: i32, _y: i32) -> Result<(), WindowError> {
        Err(WindowError::Unsupported(
            "moving a window is not available on this back-end",
        ))
    }
    /// Bring the window to the front of the stacking order.
    fn raise(&mut self) -> Result<(), WindowError> {
        Err(WindowError::Unsupported(
            "raising a window is not available on this back-end",
        ))
    }
    /// Give the window keyboard focus / activate it (JUCE's `Component::toFront(true)`: raising a window a user did
    /// not just click does not by itself move keyboard input to it — a newly opened or re-shown window, in
    /// particular, needs this said explicitly rather than left to whatever the window manager happens to do with an
    /// unfocused new window).
    fn focus(&mut self) -> Result<(), WindowError> {
        Err(WindowError::Unsupported(
            "focusing a window is not available on this back-end",
        ))
    }
    /// Ask the window to close the way its close button does: a `CloseRequested` event follows, and the application decides.
    fn request_close(&mut self) -> Result<(), WindowError> {
        Err(WindowError::Unsupported(
            "closing a window from code is not available on this back-end",
        ))
    }
    /// Ask the window system to resize the client area (physical pixels). The change arrives as a `Resized` event.
    fn resize(&mut self, _width: u32, _height: u32) -> Result<(), WindowError> {
        Err(WindowError::Unsupported(
            "resizing a window from code is not available on this back-end",
        ))
    }
    fn synthesize(&mut self, _s: Synthetic) -> Result<(), WindowError> {
        Err(WindowError::Unsupported(
            "input synthesis is not available on this back-end",
        ))
    }
    /// Enter / leave full-screen. The size change arrives as a `Resized` event (and the scale as `ScaleChanged`).
    fn set_fullscreen(&mut self, _on: bool) -> Result<(), WindowError> {
        Err(WindowError::Unsupported(
            "full-screen is not available on this back-end",
        ))
    }
    /// Whether the window is currently full-screen (as far as the back-end knows).
    fn is_fullscreen(&self) -> bool {
        false
    }
    /// Whether `minimize` / `toggle_maximize` / `is_maximized` work on this back-end.
    fn can_minimize_maximize(&self) -> bool {
        false
    }
    /// Minimise (iconify) the window.
    fn minimize(&mut self) -> Result<(), WindowError> {
        Err(WindowError::Unsupported(
            "minimising is not available on this back-end",
        ))
    }
    /// Maximise the window, or restore it when it is maximised.
    fn toggle_maximize(&mut self) -> Result<(), WindowError> {
        Err(WindowError::Unsupported(
            "maximising is not available on this back-end",
        ))
    }
    /// Whether the window is maximised (as far as the window system says).
    fn is_maximized(&self) -> bool {
        false
    }
    /// Whether this back-end honours `WindowConfig::custom_titlebar` (the window has no operating-system frame).
    fn custom_titlebar_active(&self) -> bool {
        false
    }
    /// Start an interactive move: the window system takes the pointer until the button is released.
    fn begin_move(&mut self) -> Result<(), WindowError> {
        Err(WindowError::Unsupported(
            "moving the window is not available on this back-end",
        ))
    }
    /// Start an interactive resize from an edge or corner.
    fn begin_resize(&mut self, _edge: ResizeEdge) -> Result<(), WindowError> {
        Err(WindowError::Unsupported(
            "resizing from an edge is not available on this back-end",
        ))
    }
    /// True when the window system resizes the window from its edges by itself (macOS has no call to start a resize from
    /// code): the application then neither calls `begin_resize` nor sets its own resize cursors.
    fn native_edge_resize(&self) -> bool {
        false
    }
    /// Areas (device pixels, origin top-left) where a press is never taken as a resize. Only back-ends where
    /// `native_edge_resize` is true use it, because only there the back-end decides which presses reach the window system.
    fn set_resize_exclusions(&mut self, _rects: &[sizing::PixelRect]) {}
}

/// A native window.
pub struct Window {
    inner: Box<dyn Backend>,
}

impl Window {
    /// Open a window with the back-end for this operating system.
    pub fn open(cfg: &WindowConfig) -> Result<Window, WindowError> {
        let r = Self::open_native(cfg);
        match &r {
            Ok(w) => {
                let (pw, ph) = w.size();
                yamaar_core::diag!(
                    yamaar_core::diag::Level::Info,
                    "window",
                    "opened backend={PLATFORM} size={pw}x{ph} scale={}",
                    w.scale_factor()
                );
            }
            Err(e) => yamaar_core::diag!(
                yamaar_core::diag::Level::Error,
                "window",
                "open failed: {e}"
            ),
        }
        r.map_err(|e| e.in_op("open window"))
    }

    fn open_native(cfg: &WindowConfig) -> Result<Window, WindowError> {
        let mut cfg = cfg.clone();
        if cfg.scale_override.is_none() {
            cfg.scale_override = std::env::var("YAMAAR_SCALE")
                .ok()
                .and_then(|s| s.parse::<f32>().ok())
                .filter(|s| (0.5..=8.0).contains(s));
        }
        #[cfg(all(feature = "native", unix, not(target_os = "macos")))]
        {
            return Ok(Window {
                inner: Box::new(x11::X11Window::open(&cfg)?),
            });
        }
        #[cfg(all(feature = "native", target_os = "windows"))]
        {
            return Ok(Window {
                inner: Box::new(win32::Win32Window::open(&cfg)?),
            });
        }
        #[cfg(all(feature = "native", target_os = "macos"))]
        {
            return Ok(Window {
                inner: Box::new(cocoa::CocoaWindow::open(&cfg)?),
            });
        }
        // Reached only on a platform / feature set with no back-end; otherwise a `return` above always runs first.
        #[allow(unreachable_code)]
        {
            let _ = cfg;
            Err(WindowError::Unsupported(
                "no window back-end for this platform/feature set",
            ))
        }
    }

    /// Client size in physical pixels.
    pub fn size(&self) -> (u32, u32) {
        self.inner.size()
    }
    pub fn scale_factor(&self) -> f32 {
        self.inner.scale_factor()
    }
    pub fn poll_events(&mut self, out: &mut Vec<WindowEvent>) {
        self.inner.poll_events(out)
    }
    pub fn wait_events(&mut self, out: &mut Vec<WindowEvent>, timeout: Option<Duration>) {
        self.inner.wait_events(out, timeout)
    }
    /// See `Backend::events_live`.
    pub fn events_live(
        &mut self,
        out: &mut Vec<WindowEvent>,
        wait: Option<Duration>,
        redraw: &mut LiveRedraw<'_>,
    ) {
        self.inner.events_live(out, wait, redraw)
    }
    pub fn present(
        &mut self,
        pixels: &[u32],
        width: u32,
        height: u32,
        dirty: Option<(i32, i32, i32, i32)>,
    ) {
        self.inner.present(pixels, width, height, dirty)
    }
    pub fn set_cursor(&mut self, c: CursorIcon) {
        self.inner.set_cursor(c)
    }
    pub fn set_title(&mut self, t: &str) {
        self.inner.set_title(t)
    }
    /// Enter / leave full-screen (see `Backend::set_fullscreen`).
    pub fn set_fullscreen(&mut self, on: bool) -> Result<(), WindowError> {
        self.inner.set_fullscreen(on)
    }
    pub fn is_fullscreen(&self) -> bool {
        self.inner.is_fullscreen()
    }
    /// True where the back-end can minimise and maximise the window.
    pub fn can_minimize_maximize(&self) -> bool {
        self.inner.can_minimize_maximize()
    }
    pub fn minimize(&mut self) -> Result<(), WindowError> {
        self.inner.minimize()
    }
    pub fn toggle_maximize(&mut self) -> Result<(), WindowError> {
        self.inner.toggle_maximize()
    }
    pub fn is_maximized(&self) -> bool {
        self.inner.is_maximized()
    }
    /// True when the window has no operating-system frame and the application draws its own title row.
    pub fn custom_titlebar_active(&self) -> bool {
        self.inner.custom_titlebar_active()
    }
    /// Start an interactive move from the current button press (see `Backend::begin_move`).
    pub fn begin_move(&mut self) -> Result<(), WindowError> {
        self.inner.begin_move()
    }
    /// Start an interactive resize from an edge or corner (see `Backend::begin_resize`).
    pub fn begin_resize(&mut self, edge: ResizeEdge) -> Result<(), WindowError> {
        self.inner.begin_resize(edge)
    }
    /// True when the window system resizes from the edges itself (see `Backend::native_edge_resize`).
    pub fn native_edge_resize(&self) -> bool {
        self.inner.native_edge_resize()
    }
    /// Press areas that are never a resize (see `Backend::set_resize_exclusions`).
    pub fn set_resize_exclusions(&mut self, rects: &[sizing::PixelRect]) {
        self.inner.set_resize_exclusions(rects)
    }
    /// Resize the client area (physical pixels). The change arrives as a `Resized` event.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), WindowError> {
        self.inner.resize(width, height)
    }
    /// Client-area origin in screen pixels (physical). See `Backend::position`.
    pub fn position(&self) -> Result<(i32, i32), WindowError> {
        self.inner.position()
    }
    /// Move the window (screen pixels, physical). See `Backend::set_position`.
    pub fn set_position(&mut self, x: i32, y: i32) -> Result<(), WindowError> {
        self.inner.set_position(x, y)
    }
    /// Bring the window to the front. See `Backend::raise`.
    pub fn raise(&mut self) -> Result<(), WindowError> {
        self.inner.raise()
    }
    /// Give the window keyboard focus. See `Backend::focus`.
    pub fn focus(&mut self) -> Result<(), WindowError> {
        self.inner.focus()
    }
    /// Close the window as its close button does (a `CloseRequested` event follows). See `Backend::request_close`.
    pub fn request_close(&mut self) -> Result<(), WindowError> {
        self.inner.request_close()
    }
    #[doc(hidden)]
    pub fn synthesize(&mut self, s: Synthetic) -> Result<(), WindowError> {
        self.inner.synthesize(s)
    }
}

#[cfg(test)]
mod error_tests {
    use super::*;

    #[test]
    fn errors_carry_category_subsystem_platform_and_operation() {
        let e = WindowError::Unavailable("DISPLAY is not set".into()).in_op("open window");
        assert_eq!(e.category(), "unavailable");
        let text = e.to_string();
        assert!(text.starts_with("[unavailable] window ("), "{text}");
        assert!(text.contains(PLATFORM), "{text}");
        assert!(text.contains("open window"), "{text}");
        assert!(text.ends_with("DISPLAY is not set"), "{text}");
    }

    #[test]
    fn opening_without_a_display_reports_a_contextual_error() {
        if std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty())
            || !cfg!(all(unix, not(target_os = "macos")))
        {
            return; // only meaningful on X11 without a display
        }
        let err = match Window::open(&WindowConfig::default()) {
            Ok(_) => panic!("opened a window without DISPLAY"),
            Err(e) => e,
        };
        assert_eq!(err.category(), "unavailable");
        assert!(err.to_string().contains("open window"), "{err}");
    }
}
