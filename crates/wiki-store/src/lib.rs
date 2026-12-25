//! The on-device library: installs packs and stores, searches and reads articles.
//!
//! Holds the `library.sqlite` library store (`library`, `search_index`), saved
//! articles, mutable user state kept apart from pack content, the media object
//! store (ownership, leases, install, inventory and garbage collection), the
//! online cache, the canonical record codec, and the earlier per-snapshot
//! `catalog` and `legacy_store` modules.

pub mod record_codec;

pub mod catalog;
pub mod media_objects;
pub mod media_ownership;

pub mod legacy_store;

pub mod diagnosis;
mod fault;
pub mod library;
pub mod media_gc;
pub mod media_install;
pub mod media_inventory;
pub mod media_lease;
pub mod media_manifest_install;
pub mod online_cache;
pub mod pack_media;
pub mod pack_svg;
mod private_dirs;
pub mod search_index;
pub mod shared_media;
pub mod snapshot_metadata;
pub mod user_state;

pub mod saved_articles;
