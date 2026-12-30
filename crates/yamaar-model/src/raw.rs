//! Helpers that write typed values back into the ordered `raw` object without disturbing untouched keys.
use yamaar_core::{Obj, Value};

/// Writer over a cloned `raw` object. `fresh` is true when the object was created in code (no `raw`): then every
/// known key is written. Otherwise a key is written only if it already exists with a different meaning, or if the
/// value differs from the reader's default (so a changed value always lands in the file).
pub struct Put<'a> {
    pub o: &'a mut Obj,
    pub fresh: bool,
}

impl<'a> Put<'a> {
    pub fn new(o: &'a mut Obj) -> Put<'a> {
        let fresh = o.is_empty();
        Put { o, fresh }
    }
    pub fn f64(&mut self, key: &str, v: f64, default: f64) {
        match self.o.get(key) {
            Some(e) if e.f64_or(default) == v && e.as_f64().is_some() => {}
            Some(_) => self.o.set(key, Value::Num(v)),
            None if self.fresh || v != default => self.o.set(key, Value::Num(v)),
            None => {}
        }
    }
    pub fn bool(&mut self, key: &str, v: bool, default: bool) {
        match self.o.get(key) {
            Some(e) if e.as_bool() == Some(v) => {}
            Some(_) => self.o.set(key, Value::Bool(v)),
            None if self.fresh || v != default => self.o.set(key, Value::Bool(v)),
            None => {}
        }
    }
    pub fn str(&mut self, key: &str, v: &str, default: &str) {
        match self.o.get(key) {
            Some(e) if e.as_str() == Some(v) => {}
            Some(_) => self.o.set(key, Value::Str(v.to_string())),
            None if self.fresh || v != default => self.o.set(key, Value::Str(v.to_string())),
            None => {}
        }
    }
    /// Always-present array/object member built by the caller.
    pub fn value(&mut self, key: &str, v: Value) {
        self.o.set(key, v);
    }
}

pub fn get_f64(o: &Obj, k: &str, d: f64) -> f64 {
    o.get(k).map_or(d, |v| v.f64_or(d))
}
pub fn get_i64(o: &Obj, k: &str, d: i64) -> i64 {
    o.get(k).map_or(d, |v| v.i64_or(d))
}
pub fn get_bool(o: &Obj, k: &str, d: bool) -> bool {
    o.get(k).map_or(d, |v| v.bool_or(d))
}
pub fn get_str(o: &Obj, k: &str, d: &str) -> String {
    o.get(k).and_then(|v| v.as_str()).unwrap_or(d).to_string()
}
