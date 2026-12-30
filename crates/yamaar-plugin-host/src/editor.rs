//! A plug-in's own window, whatever its format: the host makes a plain top-level window ([`crate::window`]) and the plug-in
//! puts its view inside. A view is created, attached, pumped and dropped on ONE thread.
//!
//! Which thread that is depends on the system. X11 does not care, so [`EditorHandle`] gives each editor a thread of its own.
//! Windows and macOS want the thread the plug-in was loaded on (on macOS it must be the program's main thread): there the
//! worker keeps an [`OpenEditor`] on its main thread and steps it between other work.
use crate::window::HostWindow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

/// What it takes to make a plug-in's view later, on another thread.
pub trait EditorSource: Send {
    /// Errors say why there is no view (none offered, no embedding on this system).
    fn create(&self) -> Result<Box<dyn EditorView>, String>;
}

impl EditorSource for Box<dyn EditorSource> {
    fn create(&self) -> Result<Box<dyn EditorView>, String> {
        (**self).create()
    }
}

/// A plug-in's view. Dropped before the window it is in.
pub trait EditorView {
    /// The size the plug-in wants (width, height).
    fn size(&self) -> (i32, i32);
    /// Puts the view into the host window `parent` (an X window id, an `HWND`, an `NSView*`).
    fn attach(&mut self, parent: u64) -> Result<(), String>;
    /// Runs the plug-in's own timers and handlers for up to `max_wait`.
    fn pump(&mut self, max_wait: Duration);
    /// A size the plug-in asked for since the last call.
    fn take_resize(&mut self) -> Option<(i32, i32)>;
    /// The plug-in closed its view itself.
    fn finished(&self) -> bool {
        false
    }
}

/// An open editor on the current thread.
pub struct OpenEditor {
    // declared first: the view goes while the window still exists
    view: Box<dyn EditorView>,
    win: HostWindow,
}

impl OpenEditor {
    pub fn open(source: &dyn EditorSource, title: &str) -> Result<OpenEditor, String> {
        let mut view = source.create()?;
        let (w, h) = view.size();
        let win = HostWindow::open(title, w.max(1) as u32, h.max(1) as u32)?;
        view.attach(win.id())?;
        // some views know their size only once they are in a window
        let now = view.size();
        if now != (w, h) {
            win.resize(now.0.max(1) as u32, now.1.max(1) as u32);
        }
        Ok(OpenEditor { view, win })
    }
    /// Window id and size.
    pub fn info(&self) -> (u64, (i32, i32)) {
        (self.win.id(), self.view.size())
    }
    /// Lets the plug-in's view work for up to `max_wait`. False once the window was closed.
    pub fn step(&mut self, max_wait: Duration) -> bool {
        self.view.pump(max_wait);
        if let Some((w, h)) = self.view.take_resize() {
            self.win.resize(w.max(1) as u32, h.max(1) as u32);
        }
        !self.win.closed() && !self.view.finished()
    }
}

/// An open editor window with a thread of its own.
pub struct EditorHandle {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// Id of the top-level window and its size when it opened.
    pub window: u64,
    pub size: (i32, i32),
}

impl EditorHandle {
    /// Opens the editor in a new window titled `title`. Errors: no editor, no display, the plug-in refused.
    pub fn open(source: impl EditorSource + 'static, title: &str) -> Result<EditorHandle, String> {
        if cfg!(target_os = "macos") {
            return Err(
                "on macOS a plug-in window can only be opened by the plug-in worker".into(),
            );
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let title = title.to_string();
        let flag = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("yamaar-plugin-editor".into())
            .spawn(move || {
                let mut ed = match OpenEditor::open(&source, &title) {
                    Ok(e) => e,
                    Err(e) => return drop(tx.send(Err(e))),
                };
                let _ = tx.send(Ok(ed.info()));
                while !flag.load(Ordering::Relaxed) && ed.step(Duration::from_millis(10)) {
                    crate::window::pump_events();
                }
                drop(ed);
                drop(source);
            })
            .map_err(|e| format!("cannot start the editor thread: {e}"))?;
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok((window, size))) => Ok(EditorHandle {
                stop,
                thread: Some(thread),
                window,
                size,
            }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                stop.store(true, Ordering::Relaxed);
                Err("the editor did not open within 10 seconds".into())
            }
        }
    }

    /// True while the window is open (false after the user closed it or `close` ran).
    pub fn is_open(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }

    /// Closes the window and waits for the editor thread.
    pub fn close(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for EditorHandle {
    fn drop(&mut self) {
        self.close();
    }
}
