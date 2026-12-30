//! The shell: connects a window (or a headless surface) to the UI — event translation, layout, dirty-region painting,
//! presentation. The same `Shell` code drives the real window, the self-test and the headless screenshot mode.

use std::time::{Duration, Instant};

use yamaar_gfx::{Canvas, DirtyRegion, IRect, Point, Size};
use yamaar_ui::{Cursor, Event, Key, Modifiers, MouseButton, Theme, Ui};
use yamaar_window as w;

use super::demo::Demo;

fn mods(m: w::Modifiers) -> Modifiers {
    Modifiers {
        shift: m.shift,
        ctrl: m.ctrl,
        alt: m.alt,
        meta: m.meta,
    }
}

fn key(k: w::Key) -> Key {
    match k {
        w::Key::Backspace => Key::Backspace,
        w::Key::Delete => Key::Delete,
        w::Key::Enter => Key::Enter,
        w::Key::Escape => Key::Escape,
        w::Key::Tab => Key::Tab,
        w::Key::Space => Key::Space,
        w::Key::Left => Key::Left,
        w::Key::Right => Key::Right,
        w::Key::Up => Key::Up,
        w::Key::Down => Key::Down,
        w::Key::Home => Key::Home,
        w::Key::End => Key::End,
        w::Key::PageUp => Key::PageUp,
        w::Key::PageDown => Key::PageDown,
        w::Key::F(n) => Key::F(n),
        w::Key::Char(c) => Key::Char(c),
        w::Key::Unknown => Key::Unknown,
    }
}

fn button(b: w::MouseButton) -> MouseButton {
    match b {
        w::MouseButton::Left => MouseButton::Left,
        w::MouseButton::Middle => MouseButton::Middle,
        w::MouseButton::Right => MouseButton::Right,
    }
}

/// Translate a window event (physical pixels) into a UI event (logical pixels). Resize/scale/close/expose are handled by the shell.
pub fn map_event(e: &w::WindowEvent, scale: f32) -> Option<Event> {
    let p = |x: f32, y: f32| Point::new(x / scale, y / scale);
    Some(match e {
        w::WindowEvent::MouseMove { x, y } => Event::MouseMove { pos: p(*x, *y) },
        w::WindowEvent::MouseDown {
            x, y, button: b, ..
        } => Event::MouseDown {
            pos: p(*x, *y),
            button: button(*b),
        },
        w::WindowEvent::MouseUp { x, y, button: b } => Event::MouseUp {
            pos: p(*x, *y),
            button: button(*b),
        },
        w::WindowEvent::Wheel { x, y, dx, dy } => Event::Wheel {
            pos: p(*x, *y),
            dx: *dx,
            dy: *dy,
        },
        w::WindowEvent::KeyDown { key: k, mods: m } => Event::KeyDown {
            key: key(*k),
            mods: mods(*m),
        },
        w::WindowEvent::KeyUp { key: k, mods: m } => Event::KeyUp {
            key: key(*k),
            mods: mods(*m),
        },
        w::WindowEvent::Text(c) => Event::Text(*c),
        w::WindowEvent::MouseLeave => Event::MouseLeave,
        w::WindowEvent::Focus(f) => Event::WindowFocus(*f),
        _ => return None,
    })
}

fn cursor(c: Cursor) -> w::CursorIcon {
    match c {
        Cursor::Arrow => w::CursorIcon::Arrow,
        Cursor::Hand => w::CursorIcon::Hand,
        Cursor::IBeam => w::CursorIcon::IBeam,
        Cursor::ResizeH => w::CursorIcon::ResizeH,
        Cursor::ResizeV => w::CursorIcon::ResizeV,
        Cursor::Move => w::CursorIcon::Move,
        Cursor::NotAllowed => w::CursorIcon::NotAllowed,
        Cursor::Crosshair => w::CursorIcon::Crosshair,
    }
}

/// Counters that let tests prove the redraw path is selective.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameStats {
    pub frames: u64,
    pub presented_pixels: u64,
    pub full_frame_pixels: u64,
}

pub struct Shell {
    pub ui: Ui,
    pub demo: Demo,
    pub canvas: Canvas,
    pub window: Option<w::Window>,
    pub stats: FrameStats,
    start: Instant,
    last_tick: f64,
    events: Vec<w::WindowEvent>,
    actions: Vec<yamaar_ui::Action>,
    pub quit: bool,
    last_dirty: IRect,
}

impl Shell {
    /// Headless shell (no window): `width`/`height` are *logical* pixels.
    pub fn headless(width: u32, height: u32, scale: f32, theme: Theme) -> Shell {
        let mut ui = Ui::new(theme);
        let demo = Demo::build(&mut ui);
        let canvas = Canvas::new(
            (width as f32 * scale).round() as u32,
            (height as f32 * scale).round() as u32,
            scale,
        );
        let mut s = Shell {
            ui,
            demo,
            canvas,
            window: None,
            stats: FrameStats::default(),
            start: Instant::now(),
            last_tick: 0.0,
            events: Vec::new(),
            actions: Vec::new(),
            quit: false,
            last_dirty: IRect::EMPTY,
        };
        s.apply_viewport();
        s
    }

    /// Shell with a real native window.
    pub fn with_window(cfg: &w::WindowConfig, theme: Theme) -> Result<Shell, w::WindowError> {
        let window = w::Window::open(cfg)?;
        let (pw, ph) = window.size();
        let scale = window.scale_factor();
        let mut ui = Ui::new(theme);
        let demo = Demo::build(&mut ui);
        let canvas = Canvas::new(pw, ph, scale);
        let mut s = Shell {
            ui,
            demo,
            canvas,
            window: Some(window),
            stats: FrameStats::default(),
            start: Instant::now(),
            last_tick: 0.0,
            events: Vec::new(),
            actions: Vec::new(),
            quit: false,
            last_dirty: IRect::EMPTY,
        };
        s.apply_viewport();
        Ok(s)
    }

    fn apply_viewport(&mut self) {
        let (pw, ph) = self.canvas.device_size();
        let sc = self.canvas.scale();
        self.ui
            .set_viewport(Size::new(pw as f32 / sc, ph as f32 / sc), sc);
        self.ui.layout();
        self.demo.update_size_label(&mut self.ui);
    }

    pub fn now_ms(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }

    /// Resize the drawing surface (device pixels) and relayout.
    pub fn resize(&mut self, pw: u32, ph: u32, scale: f32) {
        self.canvas.resize(pw.max(1), ph.max(1), scale);
        self.apply_viewport();
    }

    /// Feed a UI event directly (tests / scripted runs).
    pub fn feed(&mut self, e: &Event) {
        self.ui.handle_event(e);
        self.after_input();
    }

    fn after_input(&mut self) {
        self.ui.layout();
        self.actions.clear();
        self.ui.take_actions(&mut self.actions);
        if !self.actions.is_empty() {
            let acts = std::mem::take(&mut self.actions);
            self.demo.process_actions(&mut self.ui, &acts);
            self.actions = acts;
            self.actions.clear();
            self.ui.layout();
        }
    }

    /// Advance clocks by `ms` of simulated time (headless tests) or to the real time.
    pub fn tick_to(&mut self, now_ms: f64) {
        let dt = ((now_ms - self.last_tick) / 1000.0).max(0.0) as f32;
        self.last_tick = now_ms;
        self.ui.tick(now_ms);
        self.demo.tick(&mut self.ui, (now_ms / 1000.0) as f32, dt);
        self.ui.layout();
    }

    /// Paint whatever is dirty. Returns the device-pixel rectangle that changed (empty if nothing was drawn).
    pub fn render(&mut self) -> IRect {
        self.ui.layout();
        if !self.ui.has_dirty() {
            return IRect::EMPTY;
        }
        let dirty: DirtyRegion = self.ui.take_dirty();
        let bounds = dirty.bounds().intersect(&self.canvas.pixmap().bounds());
        if bounds.is_empty() {
            return IRect::EMPTY;
        }
        self.canvas.begin_frame(Some(bounds));
        self.ui.paint(&mut self.canvas);
        self.stats.frames += 1;
        self.stats.presented_pixels += (bounds.width() as u64) * (bounds.height() as u64);
        let (w, h) = self.canvas.device_size();
        self.stats.full_frame_pixels += (w as u64) * (h as u64);
        self.last_dirty = bounds;
        bounds
    }

    /// Render and push the changed area to the window (if any).
    pub fn render_and_present(&mut self) {
        let b = self.render();
        if b.is_empty() {
            return;
        }
        let (w, h) = self.canvas.device_size();
        if let Some(win) = self.window.as_mut() {
            win.present(self.canvas.pixels(), w, h, Some((b.x0, b.y0, b.x1, b.y1)));
        }
    }

    /// Process pending window events; returns `false` when the window should close.
    pub fn pump_events(&mut self, wait: Option<Duration>) -> bool {
        let mut evs = std::mem::take(&mut self.events);
        evs.clear();
        if let Some(win) = self.window.as_mut() {
            match wait {
                Some(d) => win.wait_events(&mut evs, Some(d)),
                None => win.poll_events(&mut evs),
            }
        }
        for e in &evs {
            match e {
                w::WindowEvent::CloseRequested => self.quit = true,
                w::WindowEvent::Resized { width, height } => {
                    let sc = self
                        .window
                        .as_ref()
                        .map_or(self.canvas.scale(), |w| w.scale_factor());
                    self.resize(*width, *height, sc);
                }
                w::WindowEvent::ScaleChanged { scale } => {
                    let (pw, ph) = self
                        .window
                        .as_ref()
                        .map_or(self.canvas.device_size(), |w| w.size());
                    self.resize(pw, ph, *scale);
                }
                w::WindowEvent::Expose => self.ui.invalidate_all(),
                other => {
                    if let Some(ue) = map_event(other, self.canvas.scale()) {
                        self.ui.handle_event(&ue);
                        self.after_input();
                    }
                }
            }
        }
        self.events = evs;
        if let Some(win) = self.window.as_mut() {
            win.set_cursor(cursor(self.ui.current_cursor()));
        }
        !self.quit
    }

    /// One iteration of the main loop: events, timers, paint, present. `block` allows sleeping until something happens.
    pub fn step(&mut self, block: bool) -> bool {
        let now = self.now_ms();
        let wait = if block {
            let mut next = if self.demo.is_animating() {
                Some(now + 16.0)
            } else {
                None
            };
            if let Some(t) = self.ui.next_wake() {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
            next.map(|t| Duration::from_millis((t - now).max(0.0).ceil() as u64))
        } else {
            Some(Duration::ZERO)
        };
        let keep = self.pump_events(if block {
            wait.or(Some(Duration::from_secs(3600)))
        } else {
            None
        });
        let now = self.now_ms();
        self.tick_to(now);
        self.render_and_present();
        keep
    }

    /// Run until the window is closed.
    pub fn run(&mut self) {
        self.render_and_present();
        while self.step(true) {}
    }

    pub fn save_png(&self, path: &str) -> std::io::Result<()> {
        std::fs::write(path, yamaar_gfx::png::encode_pixmap(self.canvas.pixmap()))
    }
}
