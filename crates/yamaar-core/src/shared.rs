//! Copy on write (ADR-0029): copies of a [`Shared`] value are the same memory until one of them is written.
//!
//! A project is copied in many places that only read it: an undo step, what the interface shows, what the engine plays. With the clip
//! list, the notes and the open data shared, such a copy costs next to nothing, whatever the size of the song. A write goes
//! through `DerefMut` and copies one level first, and only when somebody else still holds it.

use std::ops::{Deref, DerefMut};
use std::sync::Arc;

pub struct Shared<T>(Arc<T>);

/// A shared list. Reads and writes like a `Vec`; made from one with `into()`.
pub type List<T> = Shared<Vec<T>>;

impl<T> Shared<T> {
    pub fn new(value: T) -> Shared<T> {
        Shared(Arc::new(value))
    }

    /// Whether `self` and `other` are the same memory.
    pub fn same(&self, other: &Shared<T>) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Shared(self.0.clone())
    }
}

impl<T> Deref for Shared<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: Clone> DerefMut for Shared<T> {
    fn deref_mut(&mut self) -> &mut T {
        Arc::make_mut(&mut self.0)
    }
}

impl<T: Default> Default for Shared<T> {
    fn default() -> Self {
        Shared::new(T::default())
    }
}

impl<T> From<T> for Shared<T> {
    fn from(value: T) -> Self {
        Shared::new(value)
    }
}

impl<T: PartialEq> PartialEq for Shared<T> {
    fn eq(&self, other: &Self) -> bool {
        self.same(other) || *self.0 == *other.0
    }
}

impl<T: PartialEq> PartialEq<Vec<T>> for List<T> {
    fn eq(&self, other: &Vec<T>) -> bool {
        **self == *other
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Shared<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl<T: Clone> IntoIterator for List<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;
    fn into_iter(self) -> Self::IntoIter {
        Arc::unwrap_or_clone(self.0).into_iter()
    }
}

impl<'a, T> IntoIterator for &'a List<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl<'a, T: Clone> IntoIterator for &'a mut List<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

impl<T> FromIterator<T> for List<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        Shared::new(iter.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_is_the_same_memory_until_it_is_written() {
        let a: List<String> = vec!["x".to_string(), "y".to_string()].into();
        let mut b = a.clone();
        assert!(a.same(&b) && a == b);
        assert_eq!(b.iter().filter(|s| *s == "x").count(), 1);
        assert!(a.same(&b), "reading shares");
        b.push("z".into());
        assert!(!a.same(&b));
        assert_eq!((a.len(), b.len()), (2, 3), "the other copy is as it was");
        let at = b.as_ptr();
        b[0] = "w".into();
        assert_eq!(b.as_ptr(), at, "nobody else holds it: written in place");
        assert_ne!(a, b);
        b.truncate(2);
        b[0] = "x".into();
        assert!(!a.same(&b) && a == b, "equal by value as well");
        let all: Vec<String> = a.clone().into_iter().collect();
        assert_eq!(a, all);
        for s in &mut b {
            s.push('!');
        }
        assert_eq!(b[1], "y!");
        assert_eq!(format!("{a:?}"), r#"["x", "y"]"#);
    }
}
