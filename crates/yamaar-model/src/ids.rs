//! Typed identifiers (Master Architecture phase D). The stored project still holds bare integers (format v21 is unchanged), so
//! these are zero-cost wrappers used by the edit layer's command API: a track id can no longer be passed where a clip id or an
//! Insert number is expected. Conversions are explicit (`new` / `get`), never implicit.

use std::fmt;

macro_rules! typed_id {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(i64);
        impl $name {
            pub const fn new(v: i64) -> Self {
                $name(v)
            }
            pub const fn get(self) -> i64 {
                self.0
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    };
}

typed_id!(
    /// The id of a track (Studio track, Return, Group or Master).
    TrackId
);
typed_id!(
    /// The id of a clip.
    ClipId
);

typed_id!(
    /// The id of a Channel Rack channel (an instrument or sample source, stored in `rack.channels`).
    ChannelId
);
typed_id!(
    /// The id of a Pattern (stored in `rack.patterns`).
    PatternId
);

/// A Mixer Insert number, `1..=MAX_INSERT`. Unlike the ids above it is validated on construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InsertNo(i64);

impl InsertNo {
    pub fn new(n: i64) -> Option<InsertNo> {
        (1..=crate::inserts::MAX_INSERT)
            .contains(&n)
            .then_some(InsertNo(n))
    }
    pub const fn get(self) -> i64 {
        self.0
    }
}

impl fmt::Display for InsertNo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Insert {}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn insert_numbers_are_validated_and_ids_round_trip() {
        assert!(InsertNo::new(0).is_none());
        assert!(InsertNo::new(-3).is_none());
        assert!(InsertNo::new(crate::inserts::MAX_INSERT + 1).is_none());
        assert_eq!(InsertNo::new(5).unwrap().get(), 5);
        assert_eq!(TrackId::new(7).get(), 7);
        assert_eq!(ClipId::new(9).to_string(), "9");
    }
}
