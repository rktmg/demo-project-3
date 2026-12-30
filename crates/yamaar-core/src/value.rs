//! A JSON-like value tree with insertion-ordered objects.
//! The project crates use it both as the parse result and to carry unknown fields through a load/save cycle.

use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Value>),
    Obj(Obj),
}

/// Insertion-ordered key/value list. Keys are unique; `set` on an existing key replaces the value in place. A copy shares its entries
/// with the original until one of the two is written (see [`crate::shared`]).
#[derive(Clone, Default)]
pub struct Obj {
    /// `None` = empty: a project holds an empty object per note, which must cost no memory of its own.
    entries: Option<Arc<Entries>>,
}

type Entries = Vec<(String, Value)>;

impl std::fmt::Debug for Obj {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let entries = self.entries();
        f.debug_struct("Obj").field("entries", &entries).finish()
    }
}

impl PartialEq for Obj {
    fn eq(&self, other: &Obj) -> bool {
        match (&self.entries, &other.entries) {
            (Some(a), Some(b)) if Arc::ptr_eq(a, b) => true,
            _ => self.entries() == other.entries(),
        }
    }
}

impl Obj {
    pub fn new() -> Obj {
        Obj::default()
    }
    fn entries(&self) -> &[(String, Value)] {
        self.entries.as_ref().map_or(&[], |e| e.as_slice())
    }
    fn entries_mut(&mut self) -> &mut Entries {
        Arc::make_mut(self.entries.get_or_insert_default())
    }
    pub fn len(&self) -> usize {
        self.entries().len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries().is_empty()
    }
    pub fn contains(&self, key: &str) -> bool {
        self.entries().iter().any(|(k, _)| k == key)
    }
    pub fn get(&self, key: &str) -> Option<&Value> {
        let mut e = self.entries().iter();
        e.find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        // (looked up first: an object without the key is not copied)
        let i = self.entries().iter().position(|(k, _)| k == key)?;
        Some(&mut self.entries_mut()[i].1)
    }
    /// Replace the value of an existing key in place, or append a new key. An equal value leaves the object shared.
    pub fn set(&mut self, key: &str, value: Value) {
        match self.entries().iter().position(|(k, _)| k == key) {
            Some(i) if self.entries()[i].1 == value => {}
            Some(i) => self.entries_mut()[i].1 = value,
            None => self.entries_mut().push((key.to_string(), value)),
        }
    }
    pub fn remove(&mut self, key: &str) -> Option<Value> {
        let i = self.entries().iter().position(|(k, _)| k == key)?;
        Some(self.entries_mut().remove(i).1)
    }
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.entries().iter().map(|(k, v)| (k.as_str(), v))
    }
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries().iter().map(|(k, _)| k.as_str())
    }
    /// Whether `self` and `other` are the same memory (or both empty).
    pub fn same(&self, other: &Obj) -> bool {
        match (&self.entries, &other.entries) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => self.is_empty() && other.is_empty(),
        }
    }
    /// A rough count of the heap bytes held below this object (for memory budgets, not an exact measure).
    pub fn approx_bytes(&self) -> usize {
        self.entries()
            .iter()
            .map(|(k, v)| std::mem::size_of::<(String, Value)>() + k.len() + v.approx_bytes())
            .sum()
    }
}

impl Value {
    pub fn obj() -> Value {
        Value::Obj(Obj::new())
    }
    /// A rough count of the heap bytes held below this value (see [`Obj::approx_bytes`]).
    pub fn approx_bytes(&self) -> usize {
        match self {
            Value::Null | Value::Bool(_) | Value::Num(_) => 0,
            Value::Str(s) => s.len(),
            Value::Arr(a) => a
                .iter()
                .map(|v| std::mem::size_of::<Value>() + v.approx_bytes())
                .sum(),
            Value::Obj(o) => o.approx_bytes(),
        }
    }
    pub fn as_obj(&self) -> Option<&Obj> {
        if let Value::Obj(o) = self {
            Some(o)
        } else {
            None
        }
    }
    pub fn as_arr(&self) -> Option<&[Value]> {
        if let Value::Arr(a) = self {
            Some(a)
        } else {
            None
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        if let Value::Str(s) = self {
            Some(s)
        } else {
            None
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        if let Value::Num(n) = self {
            Some(*n)
        } else {
            None
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        if let Value::Bool(b) = self {
            Some(*b)
        } else {
            None
        }
    }
    /// Lenient getters mirroring the project reader: a wrong type gives the fallback.
    pub fn f64_or(&self, d: f64) -> f64 {
        self.as_f64().unwrap_or(d)
    }
    pub fn bool_or(&self, d: bool) -> bool {
        self.as_bool().unwrap_or(d)
    }
    /// Integer read: rounds to nearest and saturates to the `i64` range.
    pub fn i64_or(&self, d: i64) -> i64 {
        match self.as_f64() {
            Some(n) if n.is_finite() => n.round().clamp(i64::MIN as f64, i64::MAX as f64) as i64,
            _ => d,
        }
    }
}

impl From<f64> for Value {
    fn from(n: f64) -> Value {
        Value::Num(n)
    }
}
impl From<i64> for Value {
    fn from(n: i64) -> Value {
        Value::Num(n as f64)
    }
}
impl From<bool> for Value {
    fn from(b: bool) -> Value {
        Value::Bool(b)
    }
}
impl From<&str> for Value {
    fn from(s: &str) -> Value {
        Value::Str(s.to_string())
    }
}
impl From<String> for Value {
    fn from(s: String) -> Value {
        Value::Str(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_replaces_in_place_and_keeps_order() {
        let mut o = Obj::new();
        o.set("a", 1i64.into());
        o.set("b", 2i64.into());
        o.set("a", 3i64.into());
        assert_eq!(o.keys().collect::<Vec<_>>(), vec!["a", "b"]);
        assert_eq!(o.get("a").unwrap().as_f64(), Some(3.0));
        assert_eq!(o.remove("a").unwrap().as_f64(), Some(3.0));
        assert!(!o.contains("a"));
    }

    #[test]
    fn lenient_getters() {
        assert_eq!(Value::Str("x".into()).f64_or(7.0), 7.0);
        assert_eq!(Value::Num(2.6).i64_or(0), 3);
        assert_eq!(Value::Num(f64::NAN).i64_or(5), 5);
    }
}
