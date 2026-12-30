//! A top-level Cocoa window for a plug-in's view (`NSView*`). Main thread only. NOT RUN on a Mac.
//! Unsafe: messages to AppKit objects created and owned here.
#![allow(unsafe_code)]
use crate::cf;
use crate::mac::objc::{class, msg, pooled, Id, Rect, Size};
use std::ffi::c_void;

/// `NSApplication` set up as a program without a Dock icon that may still show windows. Once per process.
fn app() -> Id {
    static READY: std::sync::Once = std::sync::Once::new();
    // SAFETY: documented messages with their exact types, on the main thread.
    unsafe {
        let app = msg!(class("NSApplication"), "sharedApplication", Id);
        READY.call_once(|| {
            msg!(app, "setActivationPolicy:", i8; isize: 1); // accessory
            msg!(app, "finishLaunching", ());
            stay_awake();
        });
        app
    }
}

/// The worker is a program without a window most of the time, which macOS may slow down to save power (App Nap) while the
/// audio of the application waits for it. This says that it is at work, for as long as it runs. The computer may still go to
/// sleep.
///
/// # Safety
/// On the main thread, inside an autorelease pool.
unsafe fn stay_awake() {
    /// `NSActivityUserInitiatedAllowingIdleSystemSleep | NSActivityLatencyCritical`
    const OPTIONS: u64 = 0x00EF_FFFF | 0xFF_0000_0000;
    let Some(why) = cf::new_string("plug-in audio") else {
        return;
    };
    let info = msg!(class("NSProcessInfo"), "processInfo", Id);
    let activity = msg!(info, "beginActivityWithOptions:reason:", Id;
        u64: OPTIONS, Id: why.get() as Id);
    if !activity.is_null() {
        msg!(activity, "retain", Id); // it ends with the process
    }
}

pub struct HostWindow {
    win: Id,
    view: Id,
}

impl HostWindow {
    pub fn open(title: &str, w: u32, h: u32) -> Result<HostWindow, String> {
        pooled(|| {
            let app = app();
            let r = Rect {
                x: 200.0,
                y: 200.0,
                w: w.max(1) as f64,
                h: h.max(1) as f64,
            };
            // SAFETY: as in `app`; `alloc` + `init` gives an owned object, released in `drop`.
            unsafe {
                let win = msg!(class("NSWindow"), "alloc", Id);
                // titled, closable, miniaturisable; buffered
                let win = msg!(win, "initWithContentRect:styleMask:backing:defer:", Id;
                    Rect: r, usize: 1 | 2 | 4, usize: 2, i8: 0);
                if win.is_null() {
                    return Err("cannot create a window".into());
                }
                msg!(win, "setReleasedWhenClosed:", (); i8: 0);
                if let Some(t) = cf::new_string(title) {
                    msg!(win, "setTitle:", (); Id: t.get() as Id);
                }
                let view = msg!(win, "contentView", Id);
                msg!(win, "makeKeyAndOrderFront:", (); Id: std::ptr::null_mut());
                msg!(app, "activateIgnoringOtherApps:", (); i8: 1);
                Ok(HostWindow { win, view })
            }
        })
    }
    /// The content view, which is what a plug-in is given as the parent.
    pub fn id(&self) -> u64 {
        self.view as usize as u64
    }
    pub fn resize(&self, w: u32, h: u32) {
        let s = Size {
            w: w.max(1) as f64,
            h: h.max(1) as f64,
        };
        // SAFETY: our window.
        pooled(|| unsafe { msg!(self.win, "setContentSize:", (); Size: s) })
    }
    /// The user closed the window: it is then neither visible nor in the Dock.
    pub fn closed(&mut self) -> bool {
        // SAFETY: our window.
        pooled(|| unsafe {
            msg!(self.win, "isVisible", i8) == 0 && msg!(self.win, "isMiniaturized", i8) == 0
        })
    }
}

impl Drop for HostWindow {
    fn drop(&mut self) {
        // SAFETY: our window, closed and released once.
        pooled(|| unsafe {
            msg!(self.win, "close", ());
            msg!(self.win, "release", ());
        })
    }
}

/// Hands waiting events to the application and runs the main run loop once (timers, calls from other threads).
pub fn pump_events() {
    pooled(|| {
        let app = app();
        // SAFETY: documented messages; the mode is a constant string of the system (NSString and CFString are the same object).
        unsafe {
            let mode = cf::kCFRunLoopDefaultMode as *mut c_void;
            for _ in 0..200 {
                let e = msg!(app, "nextEventMatchingMask:untilDate:inMode:dequeue:", Id;
                    u64: u64::MAX, Id: std::ptr::null_mut(), Id: mode, i8: 1);
                if e.is_null() {
                    break;
                }
                msg!(app, "sendEvent:", (); Id: e);
            }
            cf::CFRunLoopRunInMode(cf::kCFRunLoopDefaultMode, 0.0, 0);
        }
    })
}
