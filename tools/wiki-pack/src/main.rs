//! Verification and provisional custom export of unsigned FWPACK01 envelopes.
//! These commands do not install packs or verify publisher signatures.
mod audit_diagnostic;
mod audit_public_dump;
mod build_dump_pack;
mod convert_v2;
mod css_graph_diagnostic;
mod curated_catalog;
mod fetch_public_dump;
mod inspect_v2;
mod media_maintenance;
mod mostly_tagged;
mod preview_topic;
mod project_tags;
mod resolve_topic;
mod signing;
mod split_series;
mod visual_diagnostic;

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use wiki_pack_builder::wiki_pack_format::container::{
    verify_container, verify_container_with_budget,
};
use wiki_pack_builder::wiki_pack_format::export::{
    custom_manifest_from_tree, official_manifest_from_tree, write_custom_tree, write_official_tree,
};

static NEXT_EXPORT_TEMP: AtomicU64 = AtomicU64::new(0);
use wiki_pack_builder::wiki_pack_format::manifest::{
    Counts, IndexEntry, IndexRole, License, Manifest, Origin, PackMetadata, SourceKind,
    SourceSnapshot,
};
use wiki_pack_builder::wiki_pack_format::objects::verify_manifest_directory;
use wiki_pack_builder::wiki_pack_format::stage::{
    stage_container, stage_container_stream_with_budget, stage_container_with_budget,
};

fn usage() {
    println!("Foundation Library pack CLI (provisional)");
    println!("Usage: wiki-pack verify [--json] <file.wpack> [max-input-bytes]");
    println!(
        "       wiki-pack verify-staged [--json] <file.wpack> <staged-directory> [max-input-bytes]"
    );
    println!("       wiki-pack inspect [--json] <file.wpack> [max-input-bytes]");
    println!("       wiki-pack media-maintenance <--audit-unbound|--bind-registry|--dry-run|--confirm-delete> <media-root> <existing-registry.sqlite> <max-registered> <max-scanned>");
    println!("       wiki-pack media-maintenance --run-if-due <media-root> <existing-registry.sqlite> <max-registered> <max-scanned> <interval-seconds>");
    println!("       wiki-pack media-owner-release <--dry-run|--confirm-release> <media-root> <existing-registry.sqlite> <pack|cache|pin> <owner-id> <max-candidates>");
    println!("       wiki-pack preview-topic [--json] <local-category-graph.json>");
    println!("{}", resolve_topic::USAGE);
    println!("{}", resolve_topic::DEFINITION_USAGE);
    println!("{}", project_tags::USAGE);
    println!("{}", mostly_tagged::USAGE);
    println!("{}", split_series::USAGE);
    println!("       wiki-pack list-curated [--json]");
    println!("       wiki-pack inventory-visuals <rendered.html> <document-url>");
    println!("       wiki-pack inventory-css-graph <supplied-css-graph.json>");
    println!("       wiki-pack audit-public-dump <private-source-dir> <project> <generation> <SHA256SUMS-sha256> <expected-ids> <expected-sha256> <namespace> <private-output-dir> <output-name> <max-compressed-bytes> <max-decoded-bytes>");
    println!("       wiki-pack fetch-public-inventory <project> <generation> <independent-SHA256SUMS-sha256> <private-source-dir>");
    println!("       wiki-pack confirm-public-inventory [--json] <project> <generation> <independent-SHA256SUMS-sha256> <private-source-dir>");
    println!("       wiki-pack fetch-public-member <project> <generation> <SHA256SUMS-sha256> <private-source-dir> <member-index> <max-compressed-bytes>");
    println!("       wiki-pack fetch-public-member-resume <project> <generation> <SHA256SUMS-sha256> <private-source-dir> <member-index> <max-compressed-bytes>");
    println!("       wiki-pack fetch-public-members <project> <generation> <SHA256SUMS-sha256> <private-source-dir> <max-compressed-bytes-per-member>");
    println!("       wiki-pack fetch-public-members-resume <project> <generation> <SHA256SUMS-sha256> <private-source-dir> <max-compressed-bytes-per-member>");
    println!("       wiki-pack verify-public-members [--json] <project> <generation> <SHA256SUMS-sha256> <private-source-dir> <max-compressed-bytes-per-member>");
    println!("       wiki-pack verify-public-generation-live [--json] <project> <generation> <SHA256SUMS-sha256> <private-source-dir> <max-compressed-bytes-per-member>");
    println!("       wiki-pack fetch-public-generation [--json] <project> <generation> <independent-SHA256SUMS-sha256> <private-source-dir> <max-compressed-bytes-per-member>");
    println!("       wiki-pack audit-diagnostic <revision-content.jsonl> <expected-ids.txt> <project> <generation> <namespace> <expected-sha256> [revision-sha256]");
    println!("{}", build_dump_pack::IMPORT_USAGE);
    println!("{}", build_dump_pack::BUILD_USAGE);
    println!("{}", build_dump_pack::JOB_USAGE);
    println!("{}", build_dump_pack::WORKSPACE_USAGE);
    println!("{}", build_dump_pack::USAGE);
    println!("       wiki-pack export-custom [--json] <object-dir> <pack-id> <project> <snapshot> <definition-id> <metadata.json> <output.wpack>");
    println!(
        "       wiki-pack stage-unsigned [--json] <file.wpack> <private-parent> <name> [max-input-bytes]"
    );
    println!(
        "       wiki-pack stage-unsigned-stdin [--json] <private-parent> <name> <max-spool-bytes>"
    );
    println!("       wiki-pack verify-stdin [--json] <max-input-bytes>");
    println!("       wiki-pack inspect-stdin [--json] <max-input-bytes>");
    println!("       wiki-pack export-official [--json] <object-dir> <pack-id> <project> <snapshot> <publisher> <metadata.json> <output.wpack>");
    println!("       wiki-pack signing-key-generate <new-secret-key-file>");
    println!("       wiki-pack sign-pack <secret-key-file> <official.wpack>");
    println!("       {}", convert_v2::USAGE);
    println!("       {}", convert_v2::INSTALL_USAGE);
    println!("       {}", convert_v2::ADD_MAP_USAGE);
    println!("       {}", convert_v2::ADD_REDIRECTS_USAGE);
    println!("       wiki-pack verify-pack-signature <file.wpack> <file.wpack.sig> [<publisher> <public-key-hex> <valid-from-YYYYMMDD>]");
    println!("       wiki-pack catalog-entry <official.wpack> <title> <pack-url> [<publisher> <public-key-hex> <valid-from-YYYYMMDD>]");
    println!("       wiki-pack catalog-build <publisher> <sequence> <generated-YYYYMMDD> <output-catalog.json> <entry.json>...");
    println!("       wiki-pack sign-catalog <secret-key-file> <catalog.json>");
    println!("       wiki-pack verify-catalog <catalog.json> <catalog.json.sig> [<publisher> <public-key-hex> <valid-from-YYYYMMDD>]");
    println!("       wiki-pack --help");
    println!("verify/inspect check every object of a pack file; for a current-format (FWPACK02)");
    println!("file they also verify its embedded publisher signatures against the pinned keys.");
    println!("verify-stdin and inspect-stdin do the same for a pack on stdin; sign-pack and");
    println!("verify-pack-signature read only older FWPACK01 packs; export-custom creates an");
    println!("unsigned custom envelope.");
    println!("Only library-install installs a pack. Whether the image volumes a pack lists are");
    println!("present is NOT checked.");
}

/// SHA-256 of the canonical manifest identity transcript, not an authenticated
/// publisher signature or a digest of the full archive envelope.
fn manifest_transcript_sha256(manifest: &Manifest) -> String {
    use sha2::{Digest, Sha256};
    let transcript = manifest
        .identity_transcript()
        .expect("verified manifest must have a canonical identity transcript");
    format!("{:x}", Sha256::digest(transcript))
}

fn print_inspection(manifest: Manifest, detailed: bool, json_output: bool) {
    let total_bytes: u64 = manifest.objects.iter().map(|object| object.bytes).sum();
    if json_output {
        // JSON describes local envelope integrity only. Never promote a
        // claimed official origin to authenticated publisher trust.
        let mut output = serde_json::json!({
            "schema_version": 1,
            "status": "untrusted_verification",
            "manifest_sha256": manifest_transcript_sha256(&manifest),
            "integrity_verified": true,
            "publisher_signature_verified": false,
            "offline_media_complete": false,
            "installed": false,
            "object_count": manifest.objects.len(),
            "declared_payload_bytes": total_bytes,
        });
        if detailed {
            let (origin_kind, origin_identity) = match &manifest.origin {
                Origin::Custom { definition_id } => ("custom", definition_id),
                Origin::Official { publisher } => ("official", publisher),
            };
            output["pack_id"] = serde_json::json!(manifest.pack_id);
            output["project"] = serde_json::json!(manifest.project);
            output["snapshot"] = serde_json::json!(manifest.snapshot);
            output["format_version"] = serde_json::json!(manifest.version);
            output["claimed_origin"] = serde_json::json!(origin_kind);
            output["claimed_origin_identity"] = serde_json::json!(origin_identity);
            output["metadata"] = metadata_json(&manifest.metadata);
        }
        println!("{output}");
        return;
    }
    println!(
        "Envelope integrity verified: {} objects, {} declared payload bytes",
        manifest.objects.len(),
        total_bytes
    );
    println!("Publisher signature: NOT VERIFIED");
    println!("Required offline media completeness: NOT VERIFIED");
    if detailed {
        println!("Pack ID: {}", manifest.pack_id);
        println!("Project: {}", manifest.project);
        println!("Snapshot: {}", manifest.snapshot);
        println!("Format version: {}", manifest.version);
        match manifest.origin {
            Origin::Custom { definition_id } => {
                println!("Claimed origin: custom ({definition_id})");
            }
            Origin::Official { publisher } => {
                println!("Claimed origin: official ({publisher}); claim NOT authenticated");
            }
        }
        let meta = &manifest.metadata;
        println!(
            "Claimed source: {} snapshot {} (source manifest sha256 {})",
            meta.source.kind.name(),
            meta.source.snapshot_id,
            meta.source.manifest_sha256
        );
        println!("Definition sha256: {}", meta.definition_sha256);
        println!(
            "Text licence: {}; media attribution object: {}",
            meta.license.text_spdx,
            meta.license.attribution_object.as_deref().unwrap_or("none")
        );
        for index in &meta.indexes {
            println!(
                "Index: {} ({} schema {})",
                index.path,
                index.role.name(),
                index.schema
            );
        }
        println!(
            "Declared counts: {} articles, {} redirects, {} media",
            meta.counts.articles, meta.counts.redirects, meta.counts.media
        );
    }
}

fn metadata_json(meta: &PackMetadata) -> serde_json::Value {
    serde_json::json!({
        "source": {
            "kind": meta.source.kind.name(),
            "snapshot_id": meta.source.snapshot_id,
            "manifest_sha256": meta.source.manifest_sha256,
        },
        "definition_sha256": meta.definition_sha256,
        "license": {
            "text_spdx": meta.license.text_spdx,
            "attribution_object": meta.license.attribution_object,
        },
        "indexes": meta.indexes.iter().map(|index| serde_json::json!({
            "path": index.path,
            "role": index.role.name(),
            "schema": index.schema,
        })).collect::<Vec<_>>(),
        "counts": {
            "articles": meta.counts.articles,
            "redirects": meta.counts.redirects,
            "media": meta.counts.media,
        },
    })
}

/// Strict JSON form of `PackMetadata` read by `export-custom`.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct MetadataFile {
    source: SourceFile,
    definition_sha256: String,
    license: LicenseFile,
    indexes: Vec<IndexFile>,
    counts: CountsFile,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceFile {
    kind: String,
    snapshot_id: String,
    manifest_sha256: String,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct LicenseFile {
    text_spdx: String,
    attribution_object: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct IndexFile {
    path: String,
    role: String,
    schema: u32,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CountsFile {
    articles: u64,
    redirects: u64,
    media: u64,
}

const MAX_METADATA_FILE_BYTES: u64 = 64 * 1024;

/// Read and structurally parse pack metadata. Field validity (digests, SPDX,
/// declared paths) is enforced by `Manifest::validate` during export.
fn read_metadata_file(path: &Path) -> Result<PackMetadata, String> {
    let file = File::open(path).map_err(|error| format!("cannot open metadata file: {error}"))?;
    let mut bytes = Vec::new();
    file.take(MAX_METADATA_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read metadata file: {error}"))?;
    if bytes.len() as u64 > MAX_METADATA_FILE_BYTES {
        return Err("metadata file exceeds 64 KiB".into());
    }
    let parsed: MetadataFile = serde_json::from_slice(&bytes)
        .map_err(|error| format!("invalid metadata JSON: {error}"))?;
    let kind = match parsed.source.kind.as_str() {
        "enterprise" => SourceKind::Enterprise,
        "public-dump" => SourceKind::PublicDump,
        "custom" => SourceKind::Custom,
        other => return Err(format!("unknown source kind {other:?}")),
    };
    let indexes = parsed
        .indexes
        .into_iter()
        .map(|index| {
            let role = match index.role.as_str() {
                "catalog" => IndexRole::Catalog,
                "fts5" => IndexRole::Fts5,
                other => return Err(format!("unknown index role {other:?}")),
            };
            Ok(IndexEntry {
                path: index.path,
                role,
                schema: index.schema,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(PackMetadata {
        source: SourceSnapshot {
            kind,
            snapshot_id: parsed.source.snapshot_id,
            manifest_sha256: parsed.source.manifest_sha256,
        },
        definition_sha256: parsed.definition_sha256,
        license: License {
            text_spdx: parsed.license.text_spdx,
            attribution_object: parsed.license.attribution_object,
        },
        indexes,
        counts: Counts {
            articles: parsed.counts.articles,
            redirects: parsed.counts.redirects,
            media: parsed.counts.media,
        },
    })
}

fn inspect_file(
    path: PathBuf,
    detailed: bool,
    max_input_bytes: Option<u64>,
    json_output: bool,
) -> Result<(), String> {
    if inspect_v2::is_v2(&path) {
        return inspect_v2::inspect(&path, detailed, max_input_bytes, json_output);
    }
    let file = File::open(&path).map_err(|error| format!("cannot open input: {error}"))?;
    let mut reader = BufReader::new(file);
    let manifest = match max_input_bytes {
        Some(limit) => verify_container_with_budget(&mut reader, limit),
        None => verify_container(&mut reader),
    }
    .map_err(|error| format!("envelope integrity verification failed: {error:?}"))?;
    print_inspection(manifest, detailed, json_output);
    Ok(())
}

/// Reverify a private staged object tree against a fresh validated archive.
/// The caller must ensure that the staging tree is not concurrently mutable.
/// This does NOT install packs, authenticate publishers or qualify offline media.
fn verify_staged_archive(
    archive: PathBuf,
    staged: PathBuf,
    max_input_bytes: Option<u64>,
    json_output: bool,
) -> Result<(), String> {
    if json_output && staged.to_str().is_none() {
        return Err("JSON staged directory path must be UTF-8".into());
    }
    let file = File::open(archive).map_err(|error| format!("cannot open input: {error}"))?;
    let mut reader = BufReader::new(file);
    let manifest = match max_input_bytes {
        Some(limit) => verify_container_with_budget(&mut reader, limit),
        None => verify_container(&mut reader),
    }
    .map_err(|error| format!("archive integrity verification failed: {error:?}"))?;
    let measured = verify_manifest_directory(&manifest, &staged)
        .map_err(|error| format!("staged object verification failed: {error:?}"))?;
    if json_output {
        let (origin, identity) = match &manifest.origin {
            Origin::Custom { definition_id } => ("custom", definition_id.as_str()),
            Origin::Official { publisher } => ("official", publisher.as_str()),
        };
        println!(
            "{}",
            serde_json::json!({
                "schema_version": 1,
                "status": "untrusted_staged_tree_verification",
                "manifest_sha256": manifest_transcript_sha256(&manifest),
                "staging_path": staged.to_str().expect("validated UTF-8 staged path"),
                "integrity_verified": true,
                "staged_tree_verified": true,
                "publisher_signature_verified": false,
                "offline_media_complete": false,
                "installed": false,
                "pack_id": manifest.pack_id,
                "project": manifest.project,
                "snapshot": manifest.snapshot,
                "object_count": manifest.objects.len(),
                "measured_payload_bytes": measured,
                "claimed_origin": origin,
                "claimed_origin_identity": identity,
            })
        );
    } else {
        println!(
            "Archive and staged object integrity verified: {} objects, {measured} bytes",
            manifest.objects.len()
        );
        println!("Status: UNTRUSTED STAGING ONLY; pack NOT INSTALLED");
        println!("Publisher signature: NOT VERIFIED; required offline media: NOT VERIFIED");
    }
    Ok(())
}

/// Read until `buffer` is full or the stream ends; returns the bytes read.
fn read_up_to(input: &mut impl Read, buffer: &mut [u8]) -> Result<usize, String> {
    let mut filled = 0;
    while filled < buffer.len() {
        match input.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(count) => filled += count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(format!("cannot read stdin: {error}")),
        }
    }
    Ok(filled)
}

fn inspect_stdin(max_bytes: u64, detailed: bool, json_output: bool) -> Result<(), String> {
    // Peek the magic, then hand the whole stream (magic included) to the
    // reader for its format.
    let mut magic = [0; 8];
    let mut stdin = std::io::stdin().lock();
    let peeked = read_up_to(&mut stdin, &mut magic)?;
    let mut input = std::io::Cursor::new(&magic[..peeked]).chain(stdin);
    if peeked == magic.len() && inspect_v2::is_v2_magic(&magic) {
        return inspect_v2::inspect_reader(&mut input, detailed, Some(max_bytes), json_output);
    }
    let manifest = verify_container_with_budget(&mut input, max_bytes)
        .map_err(|error| format!("stdin envelope integrity verification failed: {error:?}"))?;
    print_inspection(manifest, detailed, json_output);
    Ok(())
}

/// Create a complete provisional envelope in a private temporary file. Never
/// replace an existing destination and never publish a partially built pack.
/// The caller must own the object tree exclusively throughout both passes.
/// Pack identity fields supplied on the `export-custom` command line.
struct ExportIdentity<'a> {
    pack_id: &'a str,
    project: &'a str,
    snapshot: &'a str,
    definition_id: &'a str,
    /// `Some(publisher)` exports an (unsigned) official pack instead.
    official_publisher: Option<&'a str>,
}

fn export_custom_tree(
    source: PathBuf,
    identity: ExportIdentity<'_>,
    metadata_path: PathBuf,
    destination: PathBuf,
    json_output: bool,
) -> Result<(), String> {
    if json_output && destination.to_str().is_none() {
        return Err("JSON export destination path must be UTF-8".into());
    }
    let metadata = read_metadata_file(&metadata_path)?;
    let manifest = match identity.official_publisher {
        None => custom_manifest_from_tree(
            &source,
            identity.pack_id,
            identity.project,
            identity.snapshot,
            identity.definition_id,
            metadata,
        ),
        Some(publisher) => official_manifest_from_tree(
            &source,
            identity.pack_id,
            identity.project,
            identity.snapshot,
            publisher,
            metadata,
        ),
    }
    .map_err(|error| format!("invalid source object tree or metadata: {error:?}"))?;
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if destination.file_name().is_none() {
        return Err("output must be a filename".into());
    }
    for ancestor in parent.ancestors() {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        let meta = fs::symlink_metadata(ancestor)
            .map_err(|error| format!("unsafe output parent: {error}"))?;
        if !meta.is_dir() || meta.file_type().is_symlink() {
            return Err("output parent cannot contain symlinks or non-directories".into());
        }
    }
    let canonical_source =
        fs::canonicalize(&source).map_err(|error| format!("source directory: {error}"))?;
    let canonical_parent =
        fs::canonicalize(parent).map_err(|error| format!("output directory: {error}"))?;
    if canonical_parent.starts_with(&canonical_source) {
        return Err("cannot place the output inside the source object tree".into());
    }

    let mut staged = None;
    for _ in 0..32 {
        let candidate = parent.join(format!(
            ".fwpack-export.{}.{}.tmp",
            std::process::id(),
            NEXT_EXPORT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&candidate) {
            Ok(file) => {
                staged = Some((candidate, file));
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("cannot stage output: {error}")),
        }
    }
    let (temp_path, mut file) =
        staged.ok_or_else(|| "cannot allocate unique temporary output".to_owned())?;
    let result = (|| -> Result<(), String> {
        match identity.official_publisher {
            None => write_custom_tree(&source, &manifest, &mut file),
            Some(_) => write_official_tree(&source, &manifest, &mut file),
        }
        .map_err(|error| format!("pack export failed: {error:?}"))?;
        file.sync_all()
            .map_err(|error| format!("cannot sync packed output: {error}"))?;
        drop(file);
        let mut reader = BufReader::new(
            File::open(&temp_path).map_err(|error| format!("reopen packed output: {error}"))?,
        );
        let verified = verify_container(&mut reader)
            .map_err(|error| format!("output self-verification failed: {error:?}"))?;
        if verified != manifest {
            return Err("output manifest does not match source inventory".into());
        }
        // Atomic no-overwrite publication; a second writer cannot clobber an
        // existing user file. The temporary hard link is removed afterward.
        fs::hard_link(&temp_path, &destination)
            .map_err(|error| format!("cannot publish output (will not overwrite): {error}"))?;
        Ok(())
    })();
    let _ = fs::remove_file(&temp_path);
    result?;
    #[cfg(unix)]
    sync_export_publication(parent, &destination, |path| File::open(path)?.sync_all())?;
    if json_output {
        let declared_payload_bytes: u64 = manifest.objects.iter().map(|object| object.bytes).sum();
        println!(
            "{}",
            serde_json::json!({
                "schema_version": 1,
                "status": "untrusted_export",
                "manifest_sha256": manifest_transcript_sha256(&manifest),
                "output_path": destination.to_str().expect("JSON export path preflight"),
                "integrity_verified": true,
                "publisher_signature_verified": false,
                "offline_media_complete": false,
                "installed": false,
                "pack_id": manifest.pack_id,
                "project": manifest.project,
                "snapshot": manifest.snapshot,
                "object_count": manifest.objects.len(),
                "declared_payload_bytes": declared_payload_bytes,
                "claimed_origin": if identity.official_publisher.is_some() { "official" } else { "custom" },
                "claimed_origin_identity": identity.official_publisher.unwrap_or(identity.definition_id),
            })
        );
    } else {
        if identity.official_publisher.is_some() {
            println!(
                "Official envelope written (UNSIGNED): {}",
                destination.display()
            );
            println!(
                "Sign it with: wiki-pack sign-pack <secret-key-file> {}",
                destination.display()
            );
        } else {
            println!("Custom envelope written: {}", destination.display());
        }
        println!("Object digests: VERIFIED; publisher signature: NOT VERIFIED");
        println!("Offline media completeness: NOT VERIFIED; pack is NOT installed");
    }
    Ok(())
}

/// A failed parent-directory durability barrier must not leave a newly
/// published custom pack behind while reporting export failure. The caller
/// exclusively owns the output parent throughout publication.
#[cfg(unix)]
fn sync_export_publication(
    parent: &Path,
    destination: &Path,
    sync_parent: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<(), String> {
    if let Err(error) = sync_parent(parent) {
        fs::remove_file(destination).map_err(|rollback| {
            format!("cannot sync output directory: {error}; cannot roll back output: {rollback}")
        })?;
        File::open(parent)
            .and_then(|directory| directory.sync_all())
            .map_err(|rollback| {
                format!("cannot sync output directory: {error}; rollback sync failed: {rollback}")
            })?;
        return Err(format!(
            "cannot sync output directory: {error}; published output rolled back"
        ));
    }
    Ok(())
}

/// Emit a machine-readable receipt only after durable staging. An unsigned
/// official-origin claim is never proof of publisher identity or installation.
fn print_staging_receipt(manifest: &Manifest, staged: &Path, json_output: bool) {
    let (origin_kind, origin_identity) = match &manifest.origin {
        Origin::Custom { definition_id } => ("custom", definition_id.as_str()),
        Origin::Official { publisher } => ("official", publisher.as_str()),
    };
    if json_output {
        let declared_payload_bytes: u64 = manifest.objects.iter().map(|object| object.bytes).sum();
        println!(
            "{}",
            serde_json::json!({
                "schema_version": 1,
                "status": "untrusted_staging",
                "manifest_sha256": manifest_transcript_sha256(manifest),
                "staging_path": staged.to_str().expect("JSON staging parent preflight"),
                "integrity_verified": true,
                "publisher_signature_verified": false,
                "offline_media_complete": false,
                "installed": false,
                "pack_id": manifest.pack_id,
                "project": manifest.project,
                "snapshot": manifest.snapshot,
                "object_count": manifest.objects.len(),
                "declared_payload_bytes": declared_payload_bytes,
                "claimed_origin": origin_kind,
                "claimed_origin_identity": origin_identity,
            })
        );
        return;
    }
    println!("Envelope verified and staged: {}", staged.display());
    println!("Pack ID: {}", manifest.pack_id);
    match &manifest.origin {
        Origin::Official { publisher } => {
            println!("Claimed official publisher: {publisher}; claim NOT authenticated");
        }
        Origin::Custom { definition_id } => {
            println!("Claimed custom definition: {definition_id}");
        }
    }
    println!("Status: UNTRUSTED STAGING ONLY; pack NOT INSTALLED");
    println!("Publisher signature: NOT VERIFIED; required offline media: NOT VERIFIED");
}

/// A lossy JSON path is not a usable filesystem identity. Refuse such
/// destinations before reading input or creating a staged tree.
fn validate_json_staging_parent(parent: &Path, json_output: bool) -> Result<(), String> {
    if json_output && parent.to_str().is_none() {
        return Err("JSON staging parent path must be UTF-8".into());
    }
    Ok(())
}

/// Verify, then extract into a private staging directory. This deliberately
/// never changes installed packs or confers publisher trust.
fn stage_unsigned(
    source: PathBuf,
    parent: PathBuf,
    name: &str,
    max_input_bytes: Option<u64>,
    json_output: bool,
) -> Result<(), String> {
    validate_json_staging_parent(&parent, json_output)?;
    let input = File::open(&source).map_err(|error| format!("cannot open input: {error}"))?;
    let mut reader = BufReader::new(input);
    let result = match max_input_bytes {
        Some(limit) => stage_container_with_budget(&mut reader, &parent, name, limit),
        None => stage_container(&mut reader, &parent, name),
    };
    let (manifest, staged) =
        result.map_err(|error| format!("unsigned staging rejected: {error:?}"))?;
    print_staging_receipt(&manifest, &staged, json_output);
    Ok(())
}

/// Stage an unseekable stdin archive with an explicit spool quota. This is
/// useful for document-provider-like pipes and never activates an installation.
fn stage_unsigned_stdin(
    parent: PathBuf,
    name: &str,
    max_bytes: u64,
    json_output: bool,
) -> Result<(), String> {
    validate_json_staging_parent(&parent, json_output)?;
    let stdin = std::io::stdin();
    let (manifest, staged) =
        stage_container_stream_with_budget(&mut stdin.lock(), &parent, name, max_bytes)
            .map_err(|error| format!("unsigned stdin staging rejected: {error:?}"))?;
    print_staging_receipt(&manifest, &staged, json_output);
    Ok(())
}

fn main() {
    let mut args = env::args_os().skip(1);
    match args.next().as_deref().and_then(OsStr::to_str) {
        None | Some("--help" | "-h") if args.next().is_none() => usage(),
        Some("confirm-public-inventory") => {
            let supplied: Vec<OsString> = args.collect();
            let json = supplied.first().is_some_and(|value| value == "--json");
            let fields = if json { &supplied[1..] } else { &supplied[..] };
            if fields.len() != 4 {
                eprintln!("confirm-public-inventory requires four arguments, optionally prefixed with --json");
                usage();
                std::process::exit(2);
            }
            let Some(identity) = fields[0..3]
                .iter()
                .map(|value| value.to_str())
                .collect::<Option<Vec<_>>>()
            else {
                eprintln!("Project, generation and SHA-256 must be UTF-8");
                std::process::exit(2);
            };
            if let Err(error) = fetch_public_dump::confirm_public_inventory(
                identity[0],
                identity[1],
                identity[2],
                Path::new(&fields[3]),
                json,
            ) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("fetch-public-inventory") => {
            let fields: Vec<OsString> = args.collect();
            if fields.len() != 4 {
                eprintln!("fetch-public-inventory requires exactly four arguments");
                usage();
                std::process::exit(2);
            }
            let identity = fields[0..3]
                .iter()
                .map(|value| value.to_str())
                .collect::<Option<Vec<_>>>();
            let Some(identity) = identity else {
                eprintln!("Project, generation and SHA-256 must be UTF-8");
                std::process::exit(2);
            };
            if let Err(error) =
                fetch_public_dump::run(identity[0], identity[1], identity[2], Path::new(&fields[3]))
            {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some(command @ ("fetch-public-member" | "fetch-public-member-resume")) => {
            let fields: Vec<OsString> = args.collect();
            if fields.len() != 6 {
                eprintln!("fetch-public-member requires exactly six arguments");
                usage();
                std::process::exit(2);
            }
            let Some(identity) = [0usize, 1, 2, 4, 5]
                .iter()
                .map(|index| fields[*index].to_str())
                .collect::<Option<Vec<_>>>()
            else {
                eprintln!("Member identity, index and limits must be UTF-8");
                std::process::exit(2);
            };
            let (Ok(index), Ok(max_bytes)) =
                (identity[3].parse::<usize>(), identity[4].parse::<u64>())
            else {
                eprintln!("Member index and compressed byte limit must be decimal integers");
                std::process::exit(2);
            };
            let result = if command == "fetch-public-member-resume" {
                fetch_public_dump::run_resumed_member(
                    identity[0],
                    identity[1],
                    identity[2],
                    Path::new(&fields[3]),
                    index,
                    max_bytes,
                )
            } else {
                fetch_public_dump::run_member(
                    identity[0],
                    identity[1],
                    identity[2],
                    Path::new(&fields[3]),
                    index,
                    max_bytes,
                )
            };
            if let Err(error) = result {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some(command @ ("fetch-public-members" | "fetch-public-members-resume")) => {
            let fields: Vec<OsString> = args.collect();
            if fields.len() != 5 {
                eprintln!("fetch-public-members requires exactly five arguments");
                usage();
                std::process::exit(2);
            }
            let Some(identity) = [0usize, 1, 2, 4]
                .iter()
                .map(|index| fields[*index].to_str())
                .collect::<Option<Vec<_>>>()
            else {
                eprintln!("Generation identity and byte limit must be UTF-8");
                std::process::exit(2);
            };
            let Ok(max_bytes) = identity[3].parse::<u64>() else {
                eprintln!("Compressed byte limit must be a decimal integer");
                std::process::exit(2);
            };
            let result = if command == "fetch-public-members-resume" {
                fetch_public_dump::run_all_resumed_members(
                    identity[0],
                    identity[1],
                    identity[2],
                    Path::new(&fields[3]),
                    max_bytes,
                )
            } else {
                fetch_public_dump::run_all_members(
                    identity[0],
                    identity[1],
                    identity[2],
                    Path::new(&fields[3]),
                    max_bytes,
                )
            };
            if let Err(error) = result {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("fetch-public-generation") => {
            let supplied: Vec<OsString> = args.collect();
            let json = supplied.first().is_some_and(|value| value == "--json");
            let fields = if json { &supplied[1..] } else { &supplied[..] };
            if fields.len() != 5 {
                eprintln!("fetch-public-generation requires five arguments, optionally prefixed with --json");
                usage();
                std::process::exit(2);
            }
            let Some(identity) = [0usize, 1, 2, 4]
                .iter()
                .map(|index| fields[*index].to_str())
                .collect::<Option<Vec<_>>>()
            else {
                eprintln!("Generation identity and byte limit must be UTF-8");
                std::process::exit(2);
            };
            let Ok(max_bytes) = identity[3].parse::<u64>() else {
                eprintln!("Compressed byte limit must be a decimal integer");
                std::process::exit(2);
            };
            if let Err(error) = fetch_public_dump::fetch_public_generation(
                identity[0],
                identity[1],
                identity[2],
                Path::new(&fields[3]),
                max_bytes,
                json,
            ) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("verify-public-generation-live") => {
            let supplied: Vec<OsString> = args.collect();
            let json = supplied.first().is_some_and(|value| value == "--json");
            let fields = if json { &supplied[1..] } else { &supplied[..] };
            if fields.len() != 5 {
                eprintln!("verify-public-generation-live requires five arguments, optionally prefixed with --json");
                usage();
                std::process::exit(2);
            }
            let Some(identity) = [0usize, 1, 2, 4]
                .iter()
                .map(|index| fields[*index].to_str())
                .collect::<Option<Vec<_>>>()
            else {
                eprintln!("Generation identity and byte limit must be UTF-8");
                std::process::exit(2);
            };
            let Ok(max_bytes) = identity[3].parse::<u64>() else {
                eprintln!("Compressed byte limit must be a decimal integer");
                std::process::exit(2);
            };
            if let Err(error) = fetch_public_dump::verify_public_generation_live(
                identity[0],
                identity[1],
                identity[2],
                Path::new(&fields[3]),
                max_bytes,
                json,
            ) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("verify-public-members") => {
            let supplied: Vec<OsString> = args.collect();
            let json = supplied.first().is_some_and(|value| value == "--json");
            let fields = if json { &supplied[1..] } else { &supplied[..] };
            if fields.len() != 5 {
                eprintln!("verify-public-members requires five arguments, optionally prefixed with --json");
                usage();
                std::process::exit(2);
            }
            let Some(identity) = [0usize, 1, 2, 4]
                .iter()
                .map(|index| fields[*index].to_str())
                .collect::<Option<Vec<_>>>()
            else {
                eprintln!("Generation identity and byte limit must be UTF-8");
                std::process::exit(2);
            };

            let Ok(max_bytes) = identity[3].parse::<u64>() else {
                eprintln!("Compressed byte limit must be a decimal integer");
                std::process::exit(2);
            };
            let result = if json {
                fetch_public_dump::verify_public_members_json(
                    identity[0],
                    identity[1],
                    identity[2],
                    Path::new(&fields[3]),
                    max_bytes,
                )
            } else {
                fetch_public_dump::verify_public_members(
                    identity[0],
                    identity[1],
                    identity[2],
                    Path::new(&fields[3]),
                    max_bytes,
                )
            };
            if let Err(error) = result {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("audit-public-dump") => {
            let fields: Vec<OsString> = args.collect();
            if fields.len() != 11 {
                eprintln!("audit-public-dump requires exactly eleven arguments");
                usage();
                std::process::exit(2);
            }
            let identity = [1usize, 2, 3, 5, 6, 8, 9, 10]
                .iter()
                .map(|index| fields[*index].to_str())
                .collect::<Option<Vec<_>>>();
            let Some(identity) = identity else {
                eprintln!("Dump identity, digests, output name and limits must be UTF-8");
                std::process::exit(2);
            };
            let namespace = identity[4].parse::<i32>();
            let max_compressed = identity[6].parse::<u64>();
            let max_decoded = identity[7].parse::<u64>();
            let (Ok(namespace), Ok(max_compressed_bytes), Ok(max_decoded_bytes)) =
                (namespace, max_compressed, max_decoded)
            else {
                eprintln!("Namespace and byte limits must be decimal integers");
                std::process::exit(2);
            };
            let options = audit_public_dump::NativeDumpAudit {
                source_root: Path::new(&fields[0]),
                project: identity[0],
                generation: identity[1],
                inventory_sha256: identity[2],
                expected_path: Path::new(&fields[4]),
                expected_sha256: identity[3],
                namespace,
                output_root: Path::new(&fields[7]),
                output_name: identity[5],
                max_compressed_bytes,
                max_decoded_bytes,
            };
            if let Err(error) = audit_public_dump::run(&options) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("audit-diagnostic") => {
            let fields: Vec<OsString> = args.collect();
            if fields.len() != 6 && fields.len() != 7 {
                eprintln!(
                    "audit-diagnostic requires six arguments and an optional revision digest"
                );
                usage();
                std::process::exit(2);
            }
            let parsed = fields[2..]
                .iter()
                .map(|value| value.to_str())
                .collect::<Option<Vec<_>>>();
            let Some(parsed) = parsed else {
                eprintln!("Diagnostic scope and digest must be UTF-8");
                std::process::exit(2);
            };
            let namespace = match parsed[2].parse::<i32>() {
                Ok(value) if value >= 0 => value,
                _ => {
                    eprintln!("Diagnostic namespace must be a nonnegative 32-bit integer");
                    std::process::exit(2);
                }
            };
            if let Err(error) = audit_diagnostic::run(
                Path::new(&fields[0]),
                Path::new(&fields[1]),
                parsed[0],
                parsed[1],
                namespace,
                parsed[3],
                parsed.get(4).copied(),
            ) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("inventory-css-graph") => {
            let fields: Vec<OsString> = args.collect();
            if fields.len() != 1 {
                eprintln!("inventory-css-graph requires one local JSON input");
                usage();
                std::process::exit(2);
            }
            if let Err(error) = css_graph_diagnostic::run(Path::new(&fields[0])) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("inventory-visuals") => {
            let fields: Vec<OsString> = args.collect();
            if fields.len() != 2 {
                eprintln!("inventory-visuals requires a local HTML file and document URL");
                usage();
                std::process::exit(2);
            }
            let Some(document_url) = fields[1].to_str() else {
                eprintln!("Document URL must be UTF-8");
                std::process::exit(2);
            };
            if let Err(error) = visual_diagnostic::run(Path::new(&fields[0]), document_url) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("list-curated") => {
            let fields: Vec<OsString> = args.collect();
            let json_output = match fields.as_slice() {
                [] => false,
                [flag] if flag.as_os_str() == OsStr::new("--json") => true,
                _ => {
                    eprintln!("list-curated accepts only an optional --json flag");
                    usage();
                    std::process::exit(2);
                }
            };
            if let Err(error) = curated_catalog::run(json_output) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("preview-topic") => {
            let fields: Vec<OsString> = args.collect();
            let (json_output, input) = match fields.as_slice() {
                [input] => (false, input),
                [flag, input] if flag.as_os_str() == OsStr::new("--json") => (true, input),
                _ => {
                    eprintln!("preview-topic requires [--json] and one local JSON input");
                    usage();
                    std::process::exit(2);
                }
            };
            if let Err(error) = preview_topic::run(Path::new(input), json_output) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("media-owner-release") => {
            let fields: Vec<OsString> = args.collect();
            if fields.len() != 6
                || !matches!(fields[0].to_str(), Some("--dry-run" | "--confirm-release"))
            {
                eprintln!("media-owner-release requires explicit --dry-run or --confirm-release, root, registry, kind, owner-id and candidate limit");
                usage();
                std::process::exit(2);
            }
            let (Some(kind), Some(owner_id), Some(limit)) = (
                fields[3].to_str(),
                fields[4].to_str(),
                fields[5]
                    .to_str()
                    .and_then(|value| value.parse::<usize>().ok()),
            ) else {
                eprintln!("Owner kind/id and candidate limit must be UTF-8 decimal values");
                std::process::exit(2);
            };
            if let Err(error) = media_maintenance::release_owner(
                fields[0].to_str().unwrap(),
                Path::new(&fields[1]),
                Path::new(&fields[2]),
                kind,
                owner_id,
                limit,
            ) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("media-maintenance") => {
            let fields: Vec<OsString> = args.collect();
            let Some(mode) = fields.first().and_then(|value| value.to_str()) else {
                eprintln!("Media maintenance mode must be UTF-8");
                std::process::exit(2);
            };
            let scheduled = mode == "--run-if-due";
            if (scheduled && fields.len() != 6) || (!scheduled && fields.len() != 5) {
                eprintln!("media-maintenance requires mode, root, registry, two budgets and an interval only for --run-if-due");
                usage();
                std::process::exit(2);
            }
            if !matches!(
                mode,
                "--audit-unbound"
                    | "--bind-registry"
                    | "--dry-run"
                    | "--confirm-delete"
                    | "--run-if-due"
            ) {
                eprintln!("Explicit media maintenance mode required");
                std::process::exit(2);
            }
            let Some(limits) = fields[3..5]
                .iter()
                .map(|value| value.to_str()?.parse::<usize>().ok())
                .collect::<Option<Vec<_>>>()
            else {
                eprintln!("Media maintenance budgets must be decimal integers");
                std::process::exit(2);
            };
            let result = if scheduled {
                let interval = fields[5]
                    .to_str()
                    .and_then(|value| value.parse::<u64>().ok());
                match interval {
                    Some(seconds) => media_maintenance::run_if_due(
                        Path::new(&fields[1]),
                        Path::new(&fields[2]),
                        limits[0],
                        limits[1],
                        seconds,
                    ),
                    None => Err("scheduled interval must be a decimal integer".into()),
                }
            } else {
                media_maintenance::run(
                    mode,
                    Path::new(&fields[1]),
                    Path::new(&fields[2]),
                    limits[0],
                    limits[1],
                )
            };
            if let Err(error) = result {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some(command @ ("verify-stdin" | "inspect-stdin")) => {
            let fields: Vec<OsString> = args.collect();
            let json_output = fields
                .first()
                .is_some_and(|field| field.as_os_str() == OsStr::new("--json"));
            let values = if json_output {
                &fields[1..]
            } else {
                &fields[..]
            };
            let Some(max_bytes) = values
                .first()
                .filter(|_| values.len() == 1)
                .and_then(|value| value.to_str())
                .and_then(|value| value.parse::<u64>().ok())
            else {
                eprintln!("stdin verification requires [--json] and one decimal byte budget");
                if !json_output {
                    usage();
                }
                std::process::exit(2);
            };
            if let Err(error) = inspect_stdin(max_bytes, command == "inspect-stdin", json_output) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("stage-unsigned-stdin") => {
            let fields: Vec<OsString> = args.collect();
            let json_output = fields
                .first()
                .is_some_and(|field| field.as_os_str() == OsStr::new("--json"));
            let values = if json_output {
                &fields[1..]
            } else {
                &fields[..]
            };
            if values.len() != 3 {
                eprintln!("stage-unsigned-stdin requires [--json] and exactly three arguments");
                if !json_output {
                    usage();
                }
                std::process::exit(2);
            }
            let Some(name) = values[1].to_str() else {
                eprintln!("Staging directory name must be UTF-8");
                std::process::exit(2);
            };
            let Some(max_bytes) = values[2]
                .to_str()
                .and_then(|value| value.parse::<u64>().ok())
            else {
                eprintln!("Spool budget must be a decimal byte count");
                std::process::exit(2);
            };
            if let Err(error) =
                stage_unsigned_stdin(PathBuf::from(&values[0]), name, max_bytes, json_output)
            {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("stage-unsigned") => {
            let fields: Vec<OsString> = args.collect();
            let json_output = fields
                .first()
                .is_some_and(|field| field.as_os_str() == OsStr::new("--json"));
            let values = if json_output {
                &fields[1..]
            } else {
                &fields[..]
            };
            if values.len() != 3 && values.len() != 4 {
                eprintln!(
                    "stage-unsigned requires [--json], three arguments and an optional byte budget"
                );
                if !json_output {
                    usage();
                }
                std::process::exit(2);
            }
            let Some(name) = values[2].to_str() else {
                eprintln!("Staging directory name must be UTF-8");
                std::process::exit(2);
            };
            let max_input_bytes = if values.len() == 4 {
                let Some(limit) = values[3]
                    .to_str()
                    .and_then(|value| value.parse::<u64>().ok())
                else {
                    eprintln!("Input byte budget must be a decimal integer");
                    std::process::exit(2);
                };
                Some(limit)
            } else {
                None
            };
            if let Err(error) = stage_unsigned(
                PathBuf::from(&values[0]),
                PathBuf::from(&values[1]),
                name,
                max_input_bytes,
                json_output,
            ) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some(command @ ("export-custom" | "export-official")) => {
            let official = command == "export-official";
            let supplied: Vec<OsString> = args.collect();
            let json_output = supplied
                .first()
                .is_some_and(|field| field.as_os_str() == OsStr::new("--json"));
            let fields = if json_output {
                &supplied[1..]
            } else {
                &supplied[..]
            };
            if fields.len() != 7 {
                eprintln!("{command} requires [--json] and exactly seven arguments");
                if !json_output {
                    usage();
                }
                std::process::exit(2);
            }
            let identity = fields[1..5]
                .iter()
                .map(|value| value.to_str())
                .collect::<Option<Vec<_>>>();
            let Some(identity) = identity else {
                eprintln!("Pack identity fields must be UTF-8");
                std::process::exit(2);
            };
            if let Err(error) = export_custom_tree(
                PathBuf::from(&fields[0]),
                ExportIdentity {
                    pack_id: identity[0],
                    project: identity[1],
                    snapshot: identity[2],
                    definition_id: identity[3],
                    official_publisher: official.then_some(identity[3]),
                },
                PathBuf::from(&fields[5]),
                PathBuf::from(&fields[6]),
                json_output,
            ) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("signing-key-generate") => {
            let fields: Vec<OsString> = args.collect();
            let [path] = fields.as_slice() else {
                eprintln!("signing-key-generate requires the path of a new secret key file");
                std::process::exit(2);
            };
            if let Err(error) = signing::generate_key(PathBuf::from(path)) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("library-install") => {
            if let Err(error) = convert_v2::install(args.collect()) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("add-image-map") => {
            if let Err(error) = convert_v2::add_map(args.collect()) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("add-redirect-titles") => {
            if let Err(error) = convert_v2::add_redirects(args.collect()) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("convert-v2") => {
            if let Err(error) = convert_v2::run(args.collect()) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("sign-pack") => {
            let fields: Vec<OsString> = args.collect();
            let [key, pack] = fields.as_slice() else {
                eprintln!("sign-pack requires a secret key file and an official .wpack");
                std::process::exit(2);
            };
            if let Err(error) = signing::sign_pack(PathBuf::from(key), PathBuf::from(pack)) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("verify-pack-signature") => {
            let fields: Vec<OsString> = args.collect();
            let text = |value: &OsString| value.to_str().map(str::to_owned);
            let (pack, sig, key) = match fields.as_slice() {
                [pack, sig] => (pack, sig, None),
                [pack, sig, publisher, public, from] => {
                    let (Some(publisher), Some(public), Some(from)) =
                        (text(publisher), text(public), text(from))
                    else {
                        eprintln!("publisher, public key and date must be UTF-8");
                        std::process::exit(2);
                    };
                    (pack, sig, Some((publisher, public, from)))
                }
                _ => {
                    eprintln!("verify-pack-signature requires a pack, its signature, and optionally <publisher> <public-key-hex> <valid-from>");
                    std::process::exit(2);
                }
            };
            if let Err(error) =
                signing::verify_pack_signature(PathBuf::from(pack), PathBuf::from(sig), key)
            {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("catalog-entry") => {
            let fields: Vec<String> = args.map(|a| a.to_string_lossy().into_owned()).collect();
            let (pack, title, url, key) = match fields.as_slice() {
                [pack, title, url] => (pack, title, url, None),
                [pack, title, url, publisher, public, from] => (
                    pack,
                    title,
                    url,
                    Some((publisher.clone(), public.clone(), from.clone())),
                ),
                _ => {
                    eprintln!("catalog-entry requires <official.wpack> <title> <pack-url> [<publisher> <public-key-hex> <valid-from-YYYYMMDD>]");
                    std::process::exit(2);
                }
            };
            if let Err(error) =
                signing::catalog_entry(PathBuf::from(pack), title.clone(), url.clone(), key)
            {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("catalog-build") => {
            let fields: Vec<OsString> = args.collect();
            let text = |value: &OsString| value.to_str().map(str::to_owned);
            let [publisher, sequence, generated, output, entries @ ..] = fields.as_slice() else {
                eprintln!("catalog-build requires <publisher> <sequence> <generated> <output> <entry.json>...");
                std::process::exit(2);
            };
            let (Some(publisher), Some(Ok(sequence)), Some(generated)) = (
                text(publisher),
                text(sequence).map(|value| value.parse::<u64>()),
                text(generated),
            ) else {
                eprintln!("publisher, sequence (a number) and date must be UTF-8");
                std::process::exit(2);
            };
            if let Err(error) = signing::catalog_build(
                publisher,
                sequence,
                generated,
                entries.iter().map(PathBuf::from).collect(),
                PathBuf::from(output),
            ) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("sign-catalog") => {
            let fields: Vec<OsString> = args.collect();
            let [key, catalog] = fields.as_slice() else {
                eprintln!("sign-catalog requires a secret key file and a catalog.json");
                std::process::exit(2);
            };
            if let Err(error) = signing::sign_catalog(PathBuf::from(key), PathBuf::from(catalog)) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("verify-catalog") => {
            let fields: Vec<OsString> = args.collect();
            let text = |value: &OsString| value.to_str().map(str::to_owned);
            let (catalog, sig, key) = match fields.as_slice() {
                [catalog, sig] => (catalog, sig, None),
                [catalog, sig, publisher, public, from] => {
                    let (Some(publisher), Some(public), Some(from)) =
                        (text(publisher), text(public), text(from))
                    else {
                        eprintln!("publisher, public key and date must be UTF-8");
                        std::process::exit(2);
                    };
                    (catalog, sig, Some((publisher, public, from)))
                }
                _ => {
                    eprintln!("verify-catalog requires a catalog, its signature, and optionally <publisher> <public-key-hex> <valid-from>");
                    std::process::exit(2);
                }
            };
            if let Err(error) =
                signing::verify_catalog(PathBuf::from(catalog), PathBuf::from(sig), key)
            {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("verify-staged") => {
            let fields: Vec<OsString> = args.collect();
            let json_output = fields
                .first()
                .is_some_and(|field| field.as_os_str() == OsStr::new("--json"));
            let values = if json_output {
                &fields[1..]
            } else {
                &fields[..]
            };
            if values.len() != 2 && values.len() != 3 {
                eprintln!("verify-staged requires an archive, staged directory, and optional decimal byte budget");
                if !json_output {
                    usage();
                }
                std::process::exit(2);
            }
            let max_input_bytes = if values.len() == 3 {
                let Some(limit) = values[2]
                    .to_str()
                    .and_then(|value| value.parse::<u64>().ok())
                else {
                    eprintln!("Input byte budget must be a decimal integer");
                    std::process::exit(2);
                };
                Some(limit)
            } else {
                None
            };
            if let Err(error) = verify_staged_archive(
                PathBuf::from(&values[0]),
                PathBuf::from(&values[1]),
                max_input_bytes,
                json_output,
            ) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some(command @ ("verify" | "inspect")) => {
            let fields: Vec<OsString> = args.collect();
            let json_output = fields
                .first()
                .is_some_and(|field| field.as_os_str() == OsStr::new("--json"));
            let values = if json_output {
                &fields[1..]
            } else {
                &fields[..]
            };
            if values.len() != 1 && values.len() != 2 {
                eprintln!(
                    "Expected [--json], an input .wpack file and optional decimal byte budget"
                );
                if !json_output {
                    usage();
                }
                std::process::exit(2);
            }
            let max_input_bytes = if values.len() == 2 {
                let Some(limit) = values[1]
                    .to_str()
                    .and_then(|value| value.parse::<u64>().ok())
                else {
                    eprintln!("Input byte budget must be a decimal integer");
                    std::process::exit(2);
                };
                Some(limit)
            } else {
                None
            };
            if let Err(error) = inspect_file(
                PathBuf::from(&values[0]),
                command == "inspect",
                max_input_bytes,
                json_output,
            ) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Some("resolve-definition") => {
            let supplied: Vec<OsString> = args.collect();
            match resolve_topic::run_definition(&supplied) {
                Ok(summary) => println!("{summary}"),
                Err(error) => {
                    eprintln!("{error}");
                    std::process::exit(1);
                }
            }
        }
        Some("split-series") => {
            let supplied: Vec<OsString> = args.collect();
            match split_series::run(&supplied) {
                Ok(summary) => println!("{summary}"),
                Err(error) => {
                    eprintln!("{error}");
                    std::process::exit(1);
                }
            }
        }
        Some("add-mostly-tagged") => {
            let supplied: Vec<OsString> = args.collect();
            match mostly_tagged::run(&supplied) {
                Ok(summary) => println!("{summary}"),
                Err(error) => {
                    eprintln!("{error}");
                    std::process::exit(1);
                }
            }
        }
        Some("resolve-project-tags") => {
            let supplied: Vec<OsString> = args.collect();
            match project_tags::run(&supplied) {
                Ok(summary) => println!("{summary}"),
                Err(error) => {
                    eprintln!("{error}");
                    std::process::exit(1);
                }
            }
        }
        Some("resolve-dump-topic") => {
            let supplied: Vec<OsString> = args.collect();
            match resolve_topic::run(&supplied) {
                Ok(summary) => println!("{summary}"),
                Err(error) => {
                    eprintln!("{error}");
                    std::process::exit(1);
                }
            }
        }
        Some("workspace") => {
            let supplied: Vec<OsString> = args.collect();
            match build_dump_pack::workspace(&supplied) {
                Ok(summary) => println!("{summary}"),
                Err(error) => {
                    eprintln!("{error}");
                    std::process::exit(1);
                }
            }
        }
        Some("job") => {
            let supplied: Vec<OsString> = args.collect();
            match build_dump_pack::job(&supplied) {
                Ok(summary) => println!("{summary}"),
                Err(error) => {
                    eprintln!("{error}");
                    std::process::exit(1);
                }
            }
        }
        Some(command @ ("import" | "build")) => {
            let supplied: Vec<OsString> = args.collect();
            let result = if command == "import" {
                build_dump_pack::import(&supplied)
            } else {
                build_dump_pack::build(&supplied)
            };
            match result {
                Ok(summary) => println!("{summary}"),
                Err(error) => {
                    eprintln!("{error}");
                    std::process::exit(1);
                }
            }
        }
        Some("build-public-dump-pack") => {
            let supplied: Vec<OsString> = args.collect();
            match build_dump_pack::run(&supplied) {
                Ok(summary) => println!("{summary}"),
                Err(error) => {
                    eprintln!("{error}");
                    std::process::exit(1);
                }
            }
        }
        _ => {
            eprintln!("Unsupported or malformed command");
            usage();
            std::process::exit(2);
        }
    }
}

#[cfg(all(test, unix))]
mod export_publication_tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn failed_directory_sync_removes_newly_published_output() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let parent =
            std::env::temp_dir().join(format!("wiki-export-sync-{}-{stamp}", std::process::id()));
        fs::create_dir(&parent).unwrap();
        let destination = parent.join("new.wpack");
        fs::write(&destination, b"provisional envelope").unwrap();
        let result = sync_export_publication(&parent, &destination, |_| {
            Err(std::io::Error::other("simulated directory sync failure"))
        });
        assert!(result.is_err());
        assert!(!destination.exists());
        assert_eq!(fs::read_dir(&parent).unwrap().count(), 0);

        fs::write(&destination, b"complete envelope").unwrap();
        sync_export_publication(&parent, &destination, |path| File::open(path)?.sync_all())
            .unwrap();
        assert_eq!(fs::read(&destination).unwrap(), b"complete envelope");
        fs::remove_dir_all(parent).unwrap();
    }
}
