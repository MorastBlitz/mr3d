//! Entity identity for the scene graph.
//!
//! Ids are opaque, copyable and stable for the lifetime of a document. They are
//! allocated from a process-wide counter so that two documents can never mint
//! the same id, which keeps clipboard and log references unambiguous.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ENTITY_ID: AtomicU64 = AtomicU64::new(1);

/// An opaque scene entity identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId(u64);

impl EntityId {
    /// Allocates a fresh id. Unique within the process.
    pub fn next() -> Self {
        Self(NEXT_ENTITY_ID.fetch_add(1, Ordering::Relaxed))
    }

    /// Reconstructs an id from persisted raw bits.
    ///
    /// Only for deserialisation; it does not reserve the value against a later
    /// [`EntityId::next`] within the same process.
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    /// The underlying bits, for persistence.
    pub const fn raw(self) -> u64 {
        self.0
    }
}

impl fmt::Display for EntityId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

impl From<u64> for EntityId {
    fn from(raw: u64) -> Self {
        Self::from_raw(raw)
    }
}

impl From<EntityId> for u64 {
    fn from(id: EntityId) -> Self {
        id.raw()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocates_distinct_ids() {
        let a = EntityId::next();
        let b = EntityId::next();
        assert_ne!(a, b);
        assert!(a < b);
    }

    #[test]
    fn round_trips_raw_bits() {
        let id = EntityId::next();
        assert_eq!(EntityId::from_raw(id.raw()), id);
        assert_eq!(u64::from(id), id.raw());
    }
}
