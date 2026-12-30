//! An Audio Unit's own window: its Cocoa view (`AUCocoaUIBase`). Units without one have no editor here; the application's own
//! controls still show every parameter. macOS only, main thread only. NOT RUN on a Mac.
//! Unsafe: messages to AppKit objects, and one property that hands over two references.
#![allow(unsafe_code)]
use super::ffi::*;
use super::instance::{Link, Owner};
use crate::cf::{CfRef, Owned};
use crate::editor::{EditorSource, EditorView};
use crate::mac::objc::{class, msg, pooled, rect, Id, Size};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Source {
    owner: Arc<Owner>,
    link: Arc<Link>,
}

pub(super) fn source(owner: &Arc<Owner>, link: &Arc<Link>) -> Option<Box<dyn EditorSource>> {
    let (mut n, mut w) = (0u32, 0u8);
    // SAFETY: a live unit; valid out pointers.
    let e = unsafe { AudioUnitGetPropertyInfo(owner.unit, P_COCOA_UI, GLOBAL, 0, &mut n, &mut w) };
    (e == 0 && n as usize >= size_of::<ViewInfo>()).then(|| {
        Box::new(Source {
            owner: Arc::clone(owner),
            link: Arc::clone(link),
        }) as _
    })
}

/// `AudioUnitCocoaViewInfo` with its first class; more would be alternatives.
#[repr(C)]
struct ViewInfo {
    bundle: CfRef,
    class: CfRef,
}

impl EditorSource for Source {
    fn create(&self) -> Result<Box<dyn EditorView>, String> {
        let u = self.owner.unit;
        pooled(|| {
            // SAFETY: documented messages with their exact types; both references of the property are ours and released;
            // the further classes a unit may list are read into a larger buffer and released as well.
            unsafe {
                let mut n = 0u32;
                AudioUnitGetPropertyInfo(u, P_COCOA_UI, GLOBAL, 0, &mut n, std::ptr::null_mut());
                let mut refs: Vec<CfRef> = vec![std::ptr::null(); (n as usize / 8).clamp(2, 64)];
                let mut n = (refs.len() * 8) as u32;
                let e = AudioUnitGetProperty(
                    u,
                    P_COCOA_UI,
                    GLOBAL,
                    0,
                    refs.as_mut_ptr().cast(),
                    &mut n,
                );
                let owned: Vec<Option<Owned>> = refs.into_iter().map(|r| Owned::new(r)).collect();
                let (Some(url), Some(name)) = (&owned[0], &owned[1]) else {
                    return Err(format!(
                        "the plug-in does not say where its view is (error {e})"
                    ));
                };
                let b = msg!(class("NSBundle"), "bundleWithURL:", Id; Id: url.get() as Id);
                if b.is_null() {
                    return Err("the bundle with the plug-in's view is missing".into());
                }
                let c = msg!(b, "classNamed:", Id; Id: name.get() as Id);
                if c.is_null() {
                    return Err("the plug-in's view cannot be loaded".into());
                }
                let maker = msg!(msg!(c, "alloc", Id), "init", Id);
                let view = msg!(maker, "uiViewForAudioUnit:withSize:", Id;
                    Unit: u, Size: Size { w: 640.0, h: 480.0 });
                if !view.is_null() {
                    msg!(view, "retain", Id);
                }
                msg!(maker, "release", ());
                if view.is_null() {
                    return Err("the plug-in did not make its view".into());
                }
                let r = rect(view, "frame");
                Ok(Box::new(View {
                    view,
                    size: (r.w as i32, r.h as i32),
                    next: Instant::now(),
                    owner: Arc::clone(&self.owner),
                    link: Arc::clone(&self.link),
                }) as _)
            }
        })
    }
}

struct View {
    view: Id,
    size: (i32, i32),
    next: Instant,
    owner: Arc<Owner>,
    link: Arc<Link>,
}

impl EditorView for View {
    fn size(&self) -> (i32, i32) {
        self.size
    }
    fn attach(&mut self, parent: u64) -> Result<(), String> {
        // SAFETY: two live views, on the main thread.
        pooled(|| unsafe { msg!(parent as usize as Id, "addSubview:", (); Id: self.view) });
        Ok(())
    }
    fn pump(&mut self, max_wait: Duration) {
        // the run loop itself is run by the worker (`window::pump_events`)
        std::thread::sleep(max_wait.min(self.next.saturating_duration_since(Instant::now())));
        if Instant::now() >= self.next {
            self.next = Instant::now() + Duration::from_millis(33);
            self.link.look(self.owner.unit, false);
        }
    }
    fn take_resize(&mut self) -> Option<(i32, i32)> {
        // a view that changes its size does so itself; the window follows
        // SAFETY: a live view.
        let r = pooled(|| unsafe { rect(self.view, "frame") });
        let now = (r.w as i32, r.h as i32);
        if now == self.size || now.0 < 1 || now.1 < 1 {
            return None;
        }
        self.size = now;
        Some(now)
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: retained in `create`, released once.
        pooled(|| unsafe {
            msg!(self.view, "removeFromSuperview", ());
            msg!(self.view, "release", ());
        })
    }
}
