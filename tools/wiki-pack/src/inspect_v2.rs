//! `wiki-pack verify|inspect` for current-format (`FWPACK02`) packs
//! (REM-002): every object is checked against the manifest, and the
//! embedded signatures against the publisher keys the apps pin — the same
//! checks an install makes before anything is kept.

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use wiki_pack_builder::wiki_pack_format::manifest::Origin;
use wiki_pack_builder::wiki_pack_format::signature::{hex, OFFICIAL_KEYS};
use wiki_pack_builder::wiki_pack_format::v2::container::{verify_pack, MAGIC};
use wiki_pack_builder::wiki_pack_format::v2::manifest::PackKind;
use wiki_pack_builder::wiki_pack_format::v2::signature::{verify, Trust};

/// Whether `magic` (a stream's first eight bytes) starts a current-format pack.
pub fn is_v2_magic(magic: &[u8; 8]) -> bool {
    magic == MAGIC
}

/// Whether `path` starts like a current-format pack.
pub fn is_v2(path: &Path) -> bool {
    let mut magic = [0; 8];
    File::open(path)
        .and_then(|mut file| file.read_exact(&mut magic))
        .is_ok()
        && &magic == MAGIC
}

/// Verify `path` in full and describe it. An integrity or signature
/// failure is an error: nothing about such a pack is trusted.
pub fn inspect(
    path: &Path,
    detailed: bool,
    max_input_bytes: Option<u64>,
    json_output: bool,
) -> Result<(), String> {
    let file = File::open(path).map_err(|error| format!("cannot open input: {error}"))?;
    let mut reader = BufReader::with_capacity(1 << 20, file);
    inspect_reader(&mut reader, detailed, max_input_bytes, json_output)
}

/// [`inspect`] over any byte stream, such as stdin. The stream must start
/// at the pack's magic.
pub fn inspect_reader<R: Read>(
    reader: &mut R,
    detailed: bool,
    max_input_bytes: Option<u64>,
    json_output: bool,
) -> Result<(), String> {
    let header = verify_pack(reader, max_input_bytes.unwrap_or(u64::MAX))
        .map_err(|error| format!("pack integrity verification failed: {error:?}"))?;
    let trust = verify(&header, OFFICIAL_KEYS)
        .map_err(|error| format!("publisher signature verification failed: {error:?}"))?;
    let manifest = &header.manifest;
    let payload: u64 = manifest.objects.iter().map(|object| object.bytes).sum();
    let kind = match manifest.kind {
        PackKind::Articles => "articles",
        PackKind::Images => "images",
    };
    let (trust_name, publisher, key_id) = match &trust {
        Trust::Official { publisher, key_id } => ("official", Some(*publisher), Some(hex(key_id))),
        Trust::Custom => ("custom", None, None),
    };
    let claimed = match &manifest.origin {
        Origin::Custom { definition_id } => format!("custom ({definition_id})"),
        Origin::Official { publisher } => format!("official ({publisher})"),
    };
    if json_output {
        let mut output = serde_json::json!({
            "schema_version": 1,
            "format": 2,
            "digest": header.digest_hex(),
            "integrity_verified": true,
            "trust": trust_name,
            "publisher_signature_verified": publisher.is_some(),
            "publisher": publisher,
            "key_id": key_id,
            "installed": false,
            "kind": kind,
            "pack_id": manifest.pack_id,
            "project": manifest.project,
            "snapshot": manifest.snapshot,
            "lineage": manifest.lineage,
            "version": manifest.version,
            "image_volumes": manifest.image_volumes,
            "articles": manifest.counts.articles,
            "titles": manifest.counts.titles,
            "images": manifest.counts.images,
            "object_count": manifest.objects.len(),
            "payload_bytes": payload,
            "file_bytes": header.file_bytes(),
        });
        if detailed {
            output["claimed_origin"] = claimed.into();
            output["definition_sha256"] = manifest.definition_sha256.clone().into();
            output["text_license"] = manifest.license.text_spdx.clone().into();
            output["objects"] = manifest
                .objects
                .iter()
                .map(|object| {
                    serde_json::json!({
                        "path": object.path,
                        "bytes": object.bytes,
                        "sha256": object.sha256,
                    })
                })
                .collect();
        }
        println!("{output}");
        return Ok(());
    }
    println!(
        "Pack integrity verified (format 2): {} objects, {payload} payload bytes",
        manifest.objects.len()
    );
    match publisher {
        Some(publisher) => println!(
            "Publisher signature: VERIFIED ({publisher}, key {})",
            key_id.unwrap_or_default()
        ),
        None => println!("Publisher signature: none (custom pack, never shown as official)"),
    }
    println!(
        "{} pack {} · {} {} · lineage {} version {}",
        kind,
        manifest.pack_id,
        manifest.project,
        manifest.snapshot,
        manifest.lineage,
        manifest.version
    );
    println!(
        "{} articles, {} titles, {} images",
        manifest.counts.articles, manifest.counts.titles, manifest.counts.images
    );
    if !manifest.image_volumes.is_empty() {
        println!(
            "Needs image volumes (install these too): {}",
            manifest.image_volumes.join(", ")
        );
    }
    if detailed {
        println!("Claimed origin: {claimed}");
        println!("Definition sha256: {}", manifest.definition_sha256);
        println!("Text licence: {}", manifest.license.text_spdx);
        println!("Digest: {}", header.digest_hex());
        for object in &manifest.objects {
            println!("  {} {} {}", object.sha256, object.bytes, object.path);
        }
    }
    Ok(())
}
