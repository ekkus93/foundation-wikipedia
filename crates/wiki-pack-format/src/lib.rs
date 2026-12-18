//! Portable pack formats, verification and publisher catalogs.
//!
//! `FWPACK01` (`.wpack`): manifest, container framing, objects, trust, export,
//! staging and detached publisher signatures (`signature`, ADR 0008). `v2` is the
//! current `FWPACK02` format, with embedded signatures. `publisher_catalog` reads
//! and verifies publisher catalogs.

pub mod container;
pub mod export;
pub mod filesystem;
pub mod manifest;
pub mod media_coverage;
pub mod objects;
pub mod publisher_catalog;
pub mod signature;
pub mod stage;
pub mod trust;
pub mod v2;

/// SHA-256 of a domain-separated canonical byte transcript. This is a content
/// digest only, not a publisher signature or proof of source authenticity.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

/// Incremental canonical transcript digest. Callers can hash large graphs
/// without retaining a second complete serialized copy in memory.
pub struct Sha256Transcript(sha2::Sha256);

impl Default for Sha256Transcript {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256Transcript {
    pub fn new() -> Self {
        use sha2::Digest;
        Self(sha2::Sha256::new())
    }

    pub fn update(&mut self, bytes: &[u8]) {
        use sha2::Digest;
        self.0.update(bytes);
    }

    pub fn finish_hex(self) -> String {
        use sha2::Digest;
        format!("{:x}", self.0.finalize())
    }
}
