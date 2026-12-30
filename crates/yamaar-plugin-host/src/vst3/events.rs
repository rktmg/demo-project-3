//! `IEventList` as the host gives it to `process`: a fixed-capacity list made when the instance is prepared, so filling,
//! reading and clearing it never allocates. One list carries the notes host -> plug-in, another whatever the plug-in adds
//! (`addEvent`) while it processes. Not reference counted (it lives as long as the buffers do). A full list refuses the event
//! (`kResultFalse`) and counts it.
//! Unsafe: a C-ABI object whose methods the plug-in calls through a raw pointer.
#![allow(unsafe_code)]

use super::abi::*;
use std::ffi::c_void;

#[repr(C)]
struct ListObj {
    vtbl: *const EventListVtbl,
    events: Box<[Event]>,
    count: usize,
    refused: u32,
}

pub(super) struct EventList {
    obj: *mut ListObj,
}

// SAFETY: used by one thread at a time (the thread that runs `process`).
unsafe impl Send for EventList {}

impl Drop for EventList {
    fn drop(&mut self) {
        // SAFETY: made by Box::into_raw in `new`, freed once.
        drop(unsafe { Box::from_raw(self.obj) });
    }
}

static VTBL: EventListVtbl = EventListVtbl {
    base: FUnknownVtbl {
        query_interface: query,
        add_ref: counted_one,
        release: counted_one,
    },
    get_event_count: count,
    get_event: get,
    add_event: add,
};

unsafe extern "C" fn counted_one(_: *mut c_void) -> u32 {
    1
}
unsafe extern "C" fn query(this: *mut c_void, iid: *const u8, obj: *mut *mut c_void) -> TResult {
    if iid.is_null() || obj.is_null() {
        return INVALID_ARGUMENT;
    }
    let id = std::slice::from_raw_parts(iid, 16);
    if id == FUNKNOWN_IID || id == EVENT_LIST_IID {
        *obj = this;
        RESULT_OK
    } else {
        *obj = std::ptr::null_mut();
        NO_INTERFACE
    }
}
unsafe extern "C" fn count(this: *mut c_void) -> i32 {
    (*this.cast::<ListObj>()).count as i32
}
unsafe extern "C" fn get(this: *mut c_void, index: i32, e: *mut Event) -> TResult {
    let l = &*this.cast::<ListObj>();
    match usize::try_from(index)
        .ok()
        .filter(|i| *i < l.count && !e.is_null())
    {
        Some(i) => {
            *e = l.events[i];
            RESULT_OK
        }
        None => INVALID_ARGUMENT,
    }
}
unsafe extern "C" fn add(this: *mut c_void, e: *mut Event) -> TResult {
    let l = &mut *this.cast::<ListObj>();
    if e.is_null() {
        return INVALID_ARGUMENT;
    }
    if l.count >= l.events.len() {
        l.refused = l.refused.saturating_add(1);
        return RESULT_FALSE;
    }
    l.events[l.count] = *e;
    l.count += 1;
    RESULT_OK
}

impl EventList {
    pub(super) fn new(capacity: usize) -> EventList {
        let obj = Box::new(ListObj {
            vtbl: &VTBL,
            events: vec![Event::default(); capacity].into_boxed_slice(),
            count: 0,
            refused: 0,
        });
        EventList {
            obj: Box::into_raw(obj),
        }
    }
    pub(super) fn as_ptr(&self) -> *mut c_void {
        self.obj.cast()
    }
    pub(super) fn clear(&mut self) {
        // SAFETY: `obj` is live and nobody else uses it while `&mut self` is held (the plug-in's call has returned).
        unsafe { (*self.obj).count = 0 };
    }
    pub(super) fn len(&self) -> usize {
        // SAFETY: as above.
        unsafe { (*self.obj).count }
    }
    /// `false` (and counted) when the list is full.
    pub(super) fn push(&mut self, mut e: Event) -> bool {
        // SAFETY: `obj` is live; `e` is a valid Event.
        unsafe { add(self.obj.cast(), &mut e) == RESULT_OK }
    }
    pub(super) fn get(&self, i: usize) -> Option<Event> {
        // SAFETY: `obj` is live; the slice holds `count` initialised events.
        unsafe {
            let l = &*self.obj;
            (i < l.count).then(|| l.events[i])
        }
    }
    /// Events refused for lack of room since the last call.
    pub(super) fn take_refused(&mut self) -> u32 {
        // SAFETY: as above.
        unsafe { std::mem::take(&mut (*self.obj).refused) }
    }
}
