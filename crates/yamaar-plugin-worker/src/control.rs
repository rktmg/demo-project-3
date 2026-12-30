//! Which thread of the worker does control work (settings, values, the plug-in's window) - everything but `process`.
//!
//! Linux: the thread that also runs the audio does it between blocks, and an editor has a thread of its own ([`EditorHandle`]).
//! Windows and macOS: plug-ins expect the thread they were loaded on, with a message loop (on macOS the program's main
//! thread). There the main thread serves [`serve_main`] and the audio loop runs beside it. For a control call the plug-in is
//! moved to the main thread and back, so it never is used by two threads at once and no lock is needed; opening a window does
//! not hold up the audio. The main thread can be away for as long as a person likes: a plug-in's own file dialog runs a message
//! loop of its own there. So a call is made only once the main thread said it is waiting ([`Control::reach`]); until then the
//! audio goes on. `split` on the command line gives the same arrangement on Linux, for the tests.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::Arc;
use std::time::Duration;
use yamaar_plugin_host::editor::{EditorHandle, EditorSource, OpenEditor};
use yamaar_plugin_host::hosted::HostedInstance;
use yamaar_plugin_host::window::pump_events;

/// True where plug-ins need the main thread.
pub const SPLIT: bool = cfg!(any(windows, target_os = "macos"));

/// The plug-in of this process. It is only ever away while [`Control::call`] waits for it.
pub struct Plugin(Option<Box<dyn HostedInstance>>);
impl Plugin {
    pub fn new(p: Box<dyn HostedInstance>) -> Plugin {
        Plugin(Some(p))
    }
}
impl std::ops::Deref for Plugin {
    type Target = dyn HostedInstance;
    fn deref(&self) -> &Self::Target {
        match &self.0 {
            Some(p) => &**p,
            None => crate::sys::kill_group_and_exit(7),
        }
    }
}
impl std::ops::DerefMut for Plugin {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match &mut self.0 {
            Some(p) => &mut **p,
            None => crate::sys::kill_group_and_exit(7),
        }
    }
}

pub enum Job {
    /// "Are you there?" The main thread answers and then waits a moment for the call.
    Knock(Sender<()>),
    Call(Box<dyn FnOnce() + Send>),
    Open(Box<dyn EditorSource>, String, Sender<Result<(), String>>),
    Close,
}

enum Way {
    /// This thread; the editor on one of its own.
    Here {
        editor: Option<EditorHandle>,
        opening: Option<Receiver<Result<EditorHandle, String>>>,
    },
    Main {
        jobs: Sender<Job>,
        opening: Option<Receiver<Result<(), String>>>,
        /// A question the main thread has not answered yet.
        knock: Option<Receiver<()>>,
        is_open: Arc<AtomicBool>,
    },
}

pub struct Control(Way);

impl Control {
    pub fn here() -> Control {
        Control(Way::Here {
            editor: None,
            opening: None,
        })
    }
    /// The control for the audio thread, and what the main thread passes to [`serve_main`].
    pub fn split() -> (Control, Receiver<Job>, Arc<AtomicBool>) {
        let (jobs, rx) = channel();
        let is_open = Arc::new(AtomicBool::new(false));
        let c = Control(Way::Main {
            jobs,
            opening: None,
            knock: None,
            is_open: Arc::clone(&is_open),
        });
        (c, rx, is_open)
    }

    /// Is the thread for control work free, so that [`call`](Self::call) will not wait? Asks it, and gives it a moment to
    /// answer; ask again later otherwise.
    pub fn reach(&mut self) -> bool {
        let Way::Main { jobs, knock, .. } = &mut self.0 else {
            return true;
        };
        let answer = knock.get_or_insert_with(|| {
            let (tx, rx) = channel();
            let _ = jobs.send(Job::Knock(tx));
            rx
        });
        let r = answer.recv_timeout(KNOCK_WAIT);
        if r != Err(RecvTimeoutError::Timeout) {
            *knock = None; // here, or gone: `call` finds out which
            return true;
        }
        false
    }
    /// The answer to [`reach`](Self::reach) is not wanted any more.
    pub fn give_up(&mut self) {
        if let Way::Main { knock, .. } = &mut self.0 {
            *knock = None;
        }
    }

    /// Runs `f` on the plug-in on the right thread and waits for it.
    pub fn call<R: Send + 'static>(
        &self,
        plugin: &mut Plugin,
        f: impl FnOnce(&mut dyn HostedInstance) -> R + Send + 'static,
    ) -> R {
        match &self.0 {
            Way::Here { .. } => f(&mut **plugin),
            Way::Main { jobs, .. } => {
                let (tx, rx) = channel();
                let away = plugin.0.take();
                let job = move || {
                    if let Some(mut p) = away {
                        let r = f(&mut *p);
                        let _ = tx.send((p, r));
                    }
                };
                let sent = jobs.send(Job::Call(Box::new(job)));
                match sent.ok().and_then(|_| rx.recv().ok()) {
                    Some((back, r)) => {
                        plugin.0 = Some(back);
                        r
                    }
                    // the main thread is gone, and the plug-in with it: nothing here can go on
                    None => crate::sys::kill_group_and_exit(7),
                }
            }
        }
    }
    /// Drops the plug-in on the right thread, after its window.
    pub fn finish(mut self, inst: Plugin) {
        self.close();
        match self.0 {
            Way::Here { .. } => drop(inst),
            Way::Main { jobs, .. } => {
                let (tx, rx) = channel::<()>();
                let job = move || {
                    drop(inst);
                    drop(tx);
                };
                let _ = jobs.send(Job::Call(Box::new(job)));
                let _ = rx.recv();
            }
        }
    }

    /// Starts opening the window; [`opened`](Self::opened) says how it went.
    pub fn open(&mut self, source: Box<dyn EditorSource>, title: String) {
        match &mut self.0 {
            Way::Here { opening, .. } => {
                let (tx, rx) = channel();
                std::thread::spawn(move || tx.send(EditorHandle::open(source, &title)));
                *opening = Some(rx);
            }
            Way::Main { jobs, opening, .. } => {
                let (tx, rx) = channel();
                let _ = jobs.send(Job::Open(source, title, tx));
                *opening = Some(rx);
            }
        }
    }
    pub fn is_opening(&self) -> bool {
        match &self.0 {
            Way::Here { opening, .. } => opening.is_some(),
            Way::Main { opening, .. } => opening.is_some(),
        }
    }
    /// The result, once.
    pub fn opened(&mut self) -> Option<Result<(), String>> {
        fn look<T>(rx: &mut Option<Receiver<Result<T, String>>>) -> Option<Result<T, String>> {
            let r = match rx.as_ref()?.try_recv() {
                Ok(r) => r,
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => Err("the editor could not be opened".into()),
            };
            *rx = None;
            Some(r)
        }
        match &mut self.0 {
            Way::Here { editor, opening } => look(opening).map(|r| {
                r.map(|e| {
                    *editor = Some(e);
                })
            }),
            Way::Main { opening, .. } => look(opening),
        }
    }
    /// False after the user closed the window.
    pub fn is_open(&self) -> bool {
        match &self.0 {
            Way::Here { editor, .. } => editor.as_ref().is_some_and(EditorHandle::is_open),
            Way::Main { is_open, .. } => is_open.load(Ordering::Acquire),
        }
    }
    pub fn close(&mut self) {
        match &mut self.0 {
            Way::Here { editor, opening } => {
                *opening = None;
                *editor = None;
            }
            Way::Main { jobs, opening, .. } => {
                *opening = None;
                let _ = jobs.send(Job::Close);
            }
        }
    }
}

/// How long the audio thread waits for the main thread's word. Short: a block may be due.
const KNOCK_WAIT: Duration = Duration::from_millis(1);
/// How long the main thread waits for the call it was asked about.
const CALL_WAIT: Duration = Duration::from_millis(50);

/// The main thread's work until the audio thread is done: control calls, the plug-in's window, the system's messages.
pub fn serve_main(jobs: &Receiver<Job>, is_open: &AtomicBool) {
    let mut editor: Option<OpenEditor> = None;
    loop {
        // an open window needs attention often; without one, now and then is enough for a plug-in's own timers
        let wait = Duration::from_millis(if editor.is_some() { 1 } else { 10 });
        let mut job = jobs.recv_timeout(wait);
        while let Ok(Job::Knock(here)) = &job {
            // nobody listens any more: it gave up while this thread was away
            job = if here.send(()).is_ok() {
                jobs.recv_timeout(CALL_WAIT)
            } else {
                Err(RecvTimeoutError::Timeout)
            };
        }
        match job {
            Ok(Job::Knock(_)) => {}
            Ok(Job::Call(f)) => f(),
            Ok(Job::Open(source, title, answer)) => {
                let r = OpenEditor::open(&*source, &title).map(|e| editor = Some(e));
                is_open.store(r.is_ok(), Ordering::Release);
                let _ = answer.send(r);
            }
            Ok(Job::Close) => {
                editor = None;
                is_open.store(false, Ordering::Release);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        pump_events();
        if editor
            .as_mut()
            .is_some_and(|e| !e.step(Duration::from_millis(5)))
        {
            editor = None;
            is_open.store(false, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn a_busy_main_thread_does_not_hold_up_the_one_that_asks() {
        let (mut c, jobs, is_open) = Control::split();
        // the main thread is away, in a dialog of the plug-in
        let t = Instant::now();
        assert!(!c.reach() && !c.reach());
        c.give_up();
        assert!(!c.reach());
        assert!(t.elapsed() < Duration::from_millis(500));
        // it comes back: the question that was given up is passed over, the one that stands is answered
        let main = std::thread::spawn(move || serve_main(&jobs, &is_open));
        let t = Instant::now();
        while !c.reach() {
            assert!(t.elapsed() < Duration::from_secs(5));
        }
        assert!(c.reach(), "and asked again it is still there");
        drop(c);
        main.join().unwrap();
    }

    #[test]
    fn one_thread_is_always_there_for_itself() {
        assert!(Control::here().reach());
    }
}
