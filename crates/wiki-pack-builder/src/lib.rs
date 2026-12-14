//! Shared engine for GUI and CLI pack construction.
//!
//! This crate currently only establishes a dependency boundary. It exposes no
//! production API until its canonical TODO tasks are implemented.

pub mod build_job;
pub mod build_output;
pub mod convert_v2;
pub mod curated;
pub mod curated_preview;
pub mod dump_categories;
pub mod dump_projects;
pub mod dump_related;
pub mod dump_sql;
pub mod enterprise_graph;
pub mod gif_preflight;
pub mod graph_digest;
pub mod image_reencode;
pub mod joined_preview;
pub mod joined_related;
pub mod jpeg_preflight;
pub mod map_render;
pub mod media;
pub mod media_inventory;
pub mod osm_extract;
pub mod pack_build;
pub mod png_crc;
pub mod png_preflight;
pub mod preview;
pub mod public_dump_pack;
pub mod raster_preflight;
pub mod rebuild_compare;
pub mod related;
pub mod rendered_dependencies;
pub mod rendered_local_urls;
pub mod rendered_objects;
pub mod selection;
pub mod series;
pub mod v2_pack;
pub mod visual_discovery;
pub mod webp_preflight;
pub mod workspace;

/// Shared provisional pack envelope contract for CLI and future desktop UI.
pub use wiki_pack_format;
