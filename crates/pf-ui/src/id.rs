//! Stable widget identifiers.

use std::hash::{Hash, Hasher};

/// Identifies a widget across frames. Derived from the text or value given by
/// the caller and the enclosing [`crate::Ui::scope`]s.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(pub u64);

impl Id {
    pub const ROOT: Id = Id(0xcbf2_9ce4_8422_2325);

    /// Derives a child identifier.
    pub fn with(self, key: impl Hash) -> Id {
        let mut hasher = Fnv(self.0 ^ 0x9e37_79b9_7f4a_7c15);
        key.hash(&mut hasher);
        Id(hasher.finish())
    }
}

/// FNV-1a: unlike the standard hasher its output is specified, so identifiers
/// are the same in every build.
struct Fnv(u64);

impl Hasher for Fnv {
    fn finish(&self) -> u64 {
        // FNV barely mixes the last byte into the high bits; finish the job.
        let h = self.0;
        (h ^ (h >> 32)).wrapping_mul(0xd6e8_feb8_6659_fd93)
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}
