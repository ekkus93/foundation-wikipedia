//! Pack format v2 (`FWPACK02`, ADR 0012): article packs and image volumes,
//! with publisher signatures embedded in the header and a pack's identity
//! given by its transcript digest.

pub mod container;
pub mod image_volume_map;
pub mod manifest;
pub mod records;
pub mod signature;

#[cfg(test)]
mod tests;
