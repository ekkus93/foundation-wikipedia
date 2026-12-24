//! Shared engine for GUI and CLI pack construction.
//!
//! Builds packs from a pinned public dump (`public_dump_pack`, `pack_build`,
//! `build_job`, `build_output`), converts `FWPACK01` packs to `FWPACK02`
//! (`convert_v2`, `v2_pack`), and holds the article selection, series, curated
//! and related-article logic, the dump category, project and SQL readers, image
//! and map processing, and preview and rebuild-comparison helpers.

pub mod build_job;
pub mod build_output;
pub mod convert_v2;
pub mod curated;
pub mod curated_preview;
pub mod dump_categories;
pub mod dump_projects;
pub mod dump_redirect_names;
pub mod dump_related;
pub mod dump_sql;
pub mod enterprise_graph;
pub mod graph_digest;
pub mod image_reencode;
pub mod joined_preview;
pub mod joined_related;
pub mod map_render;
pub mod media;
pub mod osm_extract;
pub mod pack_build;
pub mod preview;
pub mod public_dump_pack;
pub mod rebuild_compare;
pub mod related;
pub mod selection;
pub mod series;
pub mod v2_pack;
pub mod visual_discovery;
pub mod workspace;

/// Shared provisional pack envelope contract for CLI and future desktop UI.
pub use wiki_pack_format;
