//! Normalized identifier: lowercased ASCII-alphanumeric, e.g. `"Fire Blast" -> "fireblast"`.
//!
//! Backed by `Arc<str>` so clones are refcount bumps. `PartialEq` short-circuits via
//! `Arc::ptr_eq`, which is what makes Id comparisons effectively free for ids that share
//! an allocation through the dex name interner.

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

// `Hash` is derived (bytewise) and `PartialEq` adds an `Arc::ptr_eq` fast path before
// the bytewise compare; both agree on equality, so the manual-eq lint can be silenced.
#[allow(clippy::derived_hash_with_manual_eq)]
#[derive(Clone, Debug, Eq, Hash, PartialOrd, Ord)]
pub struct Id(Arc<str>);

impl PartialEq for Id {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || *self.0 == *other.0
    }
}

impl Id {
    /// Strips non-alphanumeric and lowercases. Allocates a fresh `Arc<str>`; sites that
    /// need dedup should route through the dex interner to keep the `ptr_eq` fast path live.
    pub fn new(s: &str) -> Self {
        // Avoid the chars iterator + filter/map when `s` is already normalized — the case
        // for almost every static engine literal like "flashfire", "earthquake", "static".
        if s.bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9'))
        {
            return Id(Arc::from(s));
        }
        let normalized: String = s
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .collect();
        Id(Arc::from(normalized))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The empty Id. Shares a single Arc allocation so `Id::none() == Id::none()` is a ptr-eq.
    pub fn none() -> Self {
        static EMPTY_ID_INNER: std::sync::LazyLock<Arc<str>> =
            std::sync::LazyLock::new(|| Arc::from(""));
        Id((*EMPTY_ID_INNER).clone())
    }
}

impl Default for Id {
    fn default() -> Self {
        Id::none()
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for Id {
    fn from(s: &str) -> Self {
        Id::new(s)
    }
}

impl From<String> for Id {
    fn from(s: String) -> Self {
        Id::new(&s)
    }
}

impl AsRef<str> for Id {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Serialize for Id {
    fn serialize<S: Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
        ser.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let s = String::deserialize(de)?;
        Ok(Id::new(&s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_names() {
        assert_eq!(Id::new("Fire Blast"), Id::new("fireblast"));
        assert_eq!(Id::new("Thunder Wave"), Id::new("thunderwave"));
        assert_eq!(Id::new("King's Rock"), Id::new("kingsrock"));
        assert_eq!(Id::new("Mr. Mime"), Id::new("mrmime"));
    }

    #[test]
    fn empty_id() {
        assert!(Id::none().is_empty());
        assert_eq!(Id::none(), Id::new(""));
    }
}
