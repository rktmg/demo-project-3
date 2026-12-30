//! `IParameterChanges` / `IParamValueQueue` as the host gives them to `process`: fixed pools made when the instance is
//! prepared, so filling, reading and clearing them never allocates. One object serves as the input list (host -> plug-in) and
//! another as the output list (plug-in -> host, `addParameterData` allowed). Queue `i` belongs to the parameter at position
//! `i` of the instance's parameter table. The objects are not reference counted (they live as long as the buffers do).
//! Unsafe: C-ABI objects whose methods the plug-in calls through raw pointers.
#![allow(unsafe_code)]

use super::abi::*;
use super::params::ParamShared;
use std::ffi::c_void;
use std::sync::Arc;

#[repr(C)]
struct QueueObj {
    vtbl: *const ParamValueQueueVtbl,
    id: u32,
    count: usize,
    offsets: Box<[i32]>,
    values: Box<[f64]>,
}

#[repr(C)]
struct ChangesObj {
    vtbl: *const ParameterChangesVtbl,
    shared: Arc<ParamShared>,
    queues: Box<[QueueObj]>,
    /// Positions of the queues in use, in the order they were first used.
    order: Box<[u32]>,
    used: usize,
    in_use: Box<[bool]>,
}

pub(super) struct ParamChanges {
    obj: *mut ChangesObj,
}

// SAFETY: used by one thread at a time (the thread that runs `process`).
unsafe impl Send for ParamChanges {}

impl Drop for ParamChanges {
    fn drop(&mut self) {
        // SAFETY: made by Box::into_raw in `new`, freed once.
        drop(unsafe { Box::from_raw(self.obj) });
    }
}

static CHANGES_VTBL: ParameterChangesVtbl = ParameterChangesVtbl {
    base: FUnknownVtbl {
        query_interface: changes_query,
        add_ref: counted_one,
        release: counted_one,
    },
    get_parameter_count: changes_count,
    get_parameter_data: changes_data,
    add_parameter_data: changes_add,
};
static QUEUE_VTBL: ParamValueQueueVtbl = ParamValueQueueVtbl {
    base: FUnknownVtbl {
        query_interface: queue_query,
        add_ref: counted_one,
        release: counted_one,
    },
    get_parameter_id: queue_id,
    get_point_count: queue_count,
    get_point: queue_point,
    add_point: queue_add,
};

unsafe extern "C" fn counted_one(_: *mut c_void) -> u32 {
    1
}
unsafe fn answer(this: *mut c_void, iid: *const u8, obj: *mut *mut c_void, own: &Tuid) -> TResult {
    if iid.is_null() || obj.is_null() {
        return INVALID_ARGUMENT;
    }
    let id = std::slice::from_raw_parts(iid, 16);
    if id == FUNKNOWN_IID || id == *own {
        *obj = this;
        RESULT_OK
    } else {
        *obj = std::ptr::null_mut();
        NO_INTERFACE
    }
}
unsafe extern "C" fn changes_query(
    this: *mut c_void,
    iid: *const u8,
    obj: *mut *mut c_void,
) -> TResult {
    answer(this, iid, obj, &PARAMETER_CHANGES_IID)
}
unsafe extern "C" fn queue_query(
    this: *mut c_void,
    iid: *const u8,
    obj: *mut *mut c_void,
) -> TResult {
    answer(this, iid, obj, &PARAM_VALUE_QUEUE_IID)
}

unsafe extern "C" fn changes_count(this: *mut c_void) -> i32 {
    (*this.cast::<ChangesObj>()).used as i32
}
unsafe extern "C" fn changes_data(this: *mut c_void, index: i32) -> *mut c_void {
    let c = &mut *this.cast::<ChangesObj>();
    match usize::try_from(index).ok().filter(|i| *i < c.used) {
        Some(i) => c.queues.as_mut_ptr().add(c.order[i] as usize).cast(),
        None => std::ptr::null_mut(),
    }
}
unsafe extern "C" fn changes_add(
    this: *mut c_void,
    id: *const u32,
    index: *mut i32,
) -> *mut c_void {
    let c = &mut *this.cast::<ChangesObj>();
    if id.is_null() {
        return std::ptr::null_mut();
    }
    let Some(pos) = c.shared.position_of(*id) else {
        return std::ptr::null_mut();
    };
    if !c.in_use[pos] {
        c.in_use[pos] = true;
        c.order[c.used] = pos as u32;
        c.used += 1;
    }
    if !index.is_null() {
        *index = c.order[..c.used]
            .iter()
            .position(|p| *p as usize == pos)
            .unwrap_or(0) as i32;
    }
    c.queues.as_mut_ptr().add(pos).cast()
}

unsafe extern "C" fn queue_id(this: *mut c_void) -> u32 {
    (*this.cast::<QueueObj>()).id
}
unsafe extern "C" fn queue_count(this: *mut c_void) -> i32 {
    (*this.cast::<QueueObj>()).count as i32
}
unsafe extern "C" fn queue_point(
    this: *mut c_void,
    index: i32,
    offset: *mut i32,
    value: *mut f64,
) -> TResult {
    let q = &*this.cast::<QueueObj>();
    match usize::try_from(index).ok().filter(|i| *i < q.count) {
        Some(i) if !offset.is_null() && !value.is_null() => {
            *offset = q.offsets[i];
            *value = q.values[i];
            RESULT_OK
        }
        _ => INVALID_ARGUMENT,
    }
}
unsafe extern "C" fn queue_add(
    this: *mut c_void,
    offset: i32,
    value: f64,
    index: *mut i32,
) -> TResult {
    let q = &mut *this.cast::<QueueObj>();
    if q.count == q.offsets.len() {
        return RESULT_FALSE;
    }
    q.offsets[q.count] = offset;
    q.values[q.count] = value;
    if !index.is_null() {
        *index = q.count as i32;
    }
    q.count += 1;
    RESULT_OK
}

impl ParamChanges {
    /// Pools for every parameter of `shared`, each queue holding `points_cap` points.
    pub(super) fn new(shared: &Arc<ParamShared>, points_cap: usize) -> ParamChanges {
        let n = shared.len();
        let queues: Box<[QueueObj]> = (0..n)
            .map(|i| QueueObj {
                vtbl: &QUEUE_VTBL,
                id: shared.id_at(i),
                count: 0,
                offsets: vec![0; points_cap].into_boxed_slice(),
                values: vec![0.0; points_cap].into_boxed_slice(),
            })
            .collect();
        let obj = Box::new(ChangesObj {
            vtbl: &CHANGES_VTBL,
            shared: Arc::clone(shared),
            queues,
            order: vec![0; n].into_boxed_slice(),
            used: 0,
            in_use: vec![false; n].into_boxed_slice(),
        });
        ParamChanges {
            obj: Box::into_raw(obj),
        }
    }

    /// The interface pointer for `ProcessData`.
    pub(super) fn as_ptr(&self) -> *mut c_void {
        self.obj.cast()
    }

    fn inner(&mut self) -> &mut ChangesObj {
        // SAFETY: the box lives until drop; the plug-in is not running while the host calls this (the host only touches the
        // lists before and after `process`).
        unsafe { &mut *self.obj }
    }

    pub(super) fn has_points(&mut self, position: usize) -> bool {
        self.inner().in_use.get(position).copied().unwrap_or(false)
    }

    /// Appends a point (offsets must not go backwards within a queue). `false` when full, out of order or unknown.
    pub(super) fn push_point(&mut self, position: usize, offset: i32, value: f64) -> bool {
        let c = self.inner();
        if position >= c.queues.len() {
            return false;
        }
        if !c.in_use[position] {
            if c.used == c.order.len() {
                return false;
            }
            c.in_use[position] = true;
            c.order[c.used] = position as u32;
            c.used += 1;
        }
        let q = &mut c.queues[position];
        if q.count == q.offsets.len() || (q.count > 0 && offset < q.offsets[q.count - 1]) {
            return false;
        }
        q.offsets[q.count] = offset;
        q.values[q.count] = value;
        q.count += 1;
        true
    }

    /// The newest point of every queue in use: `(position, value)`.
    pub(super) fn for_each_last(&mut self, mut f: impl FnMut(usize, f64)) {
        let c = self.inner();
        for k in 0..c.used {
            let pos = c.order[k] as usize;
            let q = &c.queues[pos];
            if q.count > 0 {
                f(pos, q.values[q.count - 1]);
            }
        }
    }

    pub(super) fn clear(&mut self) {
        let c = self.inner();
        for k in 0..c.used {
            let pos = c.order[k] as usize;
            c.queues[pos].count = 0;
            c.in_use[pos] = false;
        }
        c.used = 0;
    }
}
