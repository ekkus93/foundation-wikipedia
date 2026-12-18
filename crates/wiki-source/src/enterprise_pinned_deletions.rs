//! Diagnostic integrity boundary for canonical deletion-evidence NDJSON.
//!
//! This is a local versioned interchange schema, NOT an official Wikimedia
//! deletion-feed parser. Matching caller-supplied digests cannot establish
//! upstream publisher authenticity, missing deletions, or source completeness.

use std::collections::HashSet;
use std::io::{self, BufRead, BufReader, Read};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::enterprise::JoinedEnterpriseArticle;
use crate::enterprise_ndjson::MAX_BATCH_TOMBSTONES;
use crate::enterprise_pinned::{import_pinned_enterprise_ndjson_scoped, PinnedImportError};
use crate::enterprise_verified::{enterprise_normalize, enterprise_normalize_article};
use crate::join::{DeletionMarker, PageKey};

const MAX_DELETION_LINE_BYTES: usize = 4096;
const MAX_DELETION_TOTAL_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum DeletionPinnedImportError {
    InvalidDigestPin,
    InvalidRecord,
    DuplicateRecord,
    InvalidTerminator,
    OversizedRecord,
    TooManyRecords,
    TooManyBytes,
    Read,
    DigestMismatch,
    Import(PinnedImportError),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeletionWireRecord {
    schema_version: u32,
    project: String,
    generation_id: String,
    page_id: u64,
}

struct DigestReader<R> {
    source: R,
    sha: Sha256,
}

impl<R: Read> Read for DigestReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let bytes = self.source.read(buffer)?;
        self.sha.update(&buffer[..bytes]);
        Ok(bytes)
    }
}

fn valid_digest(pin: &str) -> bool {
    pin.len() == 64 && pin.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// A canonical, explicitly versioned local deletion feed, not official raw
/// Wikimedia input. Every record must end in LF (CRLF is rejected), no empty
/// records or duplicates are tolerated, and the exact consumed bytes must
/// match an independently supplied digest pin.
pub fn decode_pinned_deletions<D: BufRead>(
    deletion_ndjson: D,
    project: &str,
    generation: &str,
    digest_pin: &str,
) -> Result<Vec<DeletionMarker>, DeletionPinnedImportError> {
    if !valid_digest(digest_pin) {
        return Err(DeletionPinnedImportError::InvalidDigestPin);
    }
    // Even an empty deletion feed must use the project identity accepted by
    // the verified source-generation and scoped live-record import boundaries.
    if !crate::valid_wiki_project(project)
        || !crate::enterprise_ndjson::valid_generation_id(generation)
    {
        return Err(DeletionPinnedImportError::InvalidRecord);
    }
    let mut reader = BufReader::new(DigestReader {
        source: deletion_ndjson,
        sha: Sha256::new(),
    });
    let mut markers = Vec::new();
    let mut seen_page_ids = HashSet::new();
    let mut bytes_read = 0usize;
    loop {
        let mut line = Vec::new();
        let bytes = (&mut reader)
            .take((MAX_DELETION_LINE_BYTES + 2) as u64)
            .read_until(b'\n', &mut line)
            .map_err(|_| DeletionPinnedImportError::Read)?;
        if bytes == 0 {
            break;
        }
        bytes_read = bytes_read
            .checked_add(bytes)
            .ok_or(DeletionPinnedImportError::TooManyBytes)?;
        if bytes_read > MAX_DELETION_TOTAL_BYTES {
            return Err(DeletionPinnedImportError::TooManyBytes);
        }
        if bytes > MAX_DELETION_LINE_BYTES {
            return Err(DeletionPinnedImportError::OversizedRecord);
        }
        // The feed is LF-only: a CR anywhere (not just before the LF) would be
        // read as JSON whitespace, so it is refused rather than normalised.
        if line.last() != Some(&b'\n') || line.contains(&b'\r') {
            return Err(DeletionPinnedImportError::InvalidTerminator);
        }
        if markers.len() >= MAX_BATCH_TOMBSTONES {
            return Err(DeletionPinnedImportError::TooManyRecords);
        }
        let record: DeletionWireRecord = serde_json::from_slice(&line[..line.len() - 1])
            .map_err(|_| DeletionPinnedImportError::InvalidRecord)?;
        if record.schema_version != 1
            || record.project != project
            || record.generation_id != generation
            || record.page_id == 0
            || record.page_id > i64::MAX as u64
        {
            return Err(DeletionPinnedImportError::InvalidRecord);
        }
        if !seen_page_ids.insert(record.page_id) {
            return Err(DeletionPinnedImportError::DuplicateRecord);
        }
        markers.push(DeletionMarker {
            page: PageKey {
                project: record.project,
                page_id: record.page_id,
            },
            generation_id: record.generation_id,
        });
    }
    let inner = reader.into_inner();
    if format!("{:x}", inner.sha.finalize()) != digest_pin.to_ascii_lowercase() {
        return Err(DeletionPinnedImportError::DigestMismatch);
    }
    Ok(markers)
}

/// Typed local import scope and independently supplied SHA-256 pins.
/// Upstream identity and digest authority must be proven by the caller.
pub struct PinnedEnterpriseInputs<'a> {
    pub project: &'a str,
    pub generation: &'a str,
    pub structured_sha256: &'a str,
    pub regular_sha256: &'a str,
    pub deletion_sha256: &'a str,
}

/// Only returns joined articles after all three independently pinned inputs
/// pass their local byte-integrity and scoped revision/deletion checks.
/// The three supplied hashes remain unauthenticated unless the caller separately
/// establishes publication origin, generation identity and feed completeness.
pub fn import_pinned_enterprise_with_deletions<S: BufRead, R: BufRead, D: BufRead>(
    structured: S,
    regular: R,
    deletion_ndjson: D,
    pins: PinnedEnterpriseInputs<'_>,
) -> Result<Vec<JoinedEnterpriseArticle>, DeletionPinnedImportError> {
    let deleted = decode_pinned_deletions(
        deletion_ndjson,
        pins.project,
        pins.generation,
        pins.deletion_sha256,
    )?;
    import_pinned_enterprise_ndjson_scoped(
        structured,
        regular,
        pins.project,
        pins.generation,
        deleted,
        pins.structured_sha256,
        pins.regular_sha256,
    )
    .map_err(DeletionPinnedImportError::Import)
}

/// Canonicalize the full deletion-aware, digest-pinned batch only after all
/// three integrity and revision-consistency checks have passed.
#[derive(Debug, PartialEq, Eq)]
pub enum CanonicalDeletionPinnedError {
    Import(DeletionPinnedImportError),
    Normalize(enterprise_normalize::NormalizeError),
}

pub fn import_pinned_canonical_enterprise_with_deletions<S: BufRead, R: BufRead, D: BufRead>(
    structured: S,
    regular: R,
    deletion_ndjson: D,
    pins: PinnedEnterpriseInputs<'_>,
) -> Result<Vec<enterprise_normalize::CanonicalEnterpriseArticle>, CanonicalDeletionPinnedError> {
    let joined =
        import_pinned_enterprise_with_deletions(structured, regular, deletion_ndjson, pins)
            .map_err(CanonicalDeletionPinnedError::Import)?;
    enterprise_normalize_article::normalize_enterprise_batch(&joined)
        .map_err(CanonicalDeletionPinnedError::Normalize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const STRUCTURED: &str = r#"{"name":"Example","identifier":1,"version":{"identifier":17},"is_part_of":{"identifier":"enwiki"},"in_language":{"identifier":"en"},"namespace":{"identifier":0},"date_modified":"2026-10-10T00:00:00Z"}"#;
    const REGULAR: &str = r#"{"name":"Example","identifier":1,"version":{"identifier":17},"is_part_of":{"identifier":"enwiki"},"in_language":{"identifier":"en"},"namespace":{"identifier":0},"date_modified":"2026-10-10T00:00:00Z","article_body":{"html":"<article>Example</article>"},"categories":[{"name":"Science"}],"redirects":[]}"#;
    const DELETION: &str =
        "{\"schema_version\":1,\"project\":\"enwiki\",\"generation_id\":\"20261010\",\"page_id\":2}\n";

    fn pin(value: &str) -> String {
        format!("{:x}", Sha256::digest(value.as_bytes()))
    }

    fn import(
        deleted: &str,
        deleted_digest: &str,
    ) -> Result<Vec<JoinedEnterpriseArticle>, DeletionPinnedImportError> {
        import_pinned_enterprise_with_deletions(
            Cursor::new(STRUCTURED),
            Cursor::new(REGULAR),
            Cursor::new(deleted),
            PinnedEnterpriseInputs {
                project: "enwiki",
                generation: "20261010",
                structured_sha256: &pin(STRUCTURED),
                regular_sha256: &pin(REGULAR),
                deletion_sha256: deleted_digest,
            },
        )
    }

    #[test]
    fn empty_deletion_feed_cannot_claim_an_invalid_project() {
        for project in ["", "_enwiki", "enwiki_", "123wiki", "___", "Enwiki"] {
            assert_eq!(
                decode_pinned_deletions(Cursor::new(vec![0xff]), project, "20261010", &pin(""),),
                Err(DeletionPinnedImportError::InvalidRecord),
                "{project}"
            );
        }
        assert!(
            decode_pinned_deletions(Cursor::new(""), "zh_min_nanwiki", "20261010", &pin(""),)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn empty_deletion_feed_cannot_claim_invalid_generation() {
        for generation in ["", ".hidden", "trailing.", "a/b", "space here", "../"] {
            assert_eq!(
                decode_pinned_deletions(Cursor::new(""), "enwiki", generation, &pin("")),
                Err(DeletionPinnedImportError::InvalidRecord),
                "{generation}"
            );
        }
    }

    #[test]
    fn joins_scoped_pinned_live_records_with_versioned_deletion_feed() {
        let joined = import(DELETION, &pin(DELETION)).unwrap();
        assert_eq!(joined.len(), 1);
        assert_eq!(joined[0].structured.page.page_id, 1);
        // An empty feed has a distinct valid pin but is NOT proof of deletion
        // completeness or a valid official publisher receipt.
        assert_eq!(import("", &pin("")).unwrap().len(), 1);
    }

    #[test]
    fn canonical_import_requires_all_three_scoped_pins() {
        let structured_pin = pin(STRUCTURED);
        let regular_pin = pin(REGULAR);
        let deletion_pin = pin(DELETION);
        let canonical = import_pinned_canonical_enterprise_with_deletions(
            Cursor::new(STRUCTURED),
            Cursor::new(REGULAR),
            Cursor::new(DELETION),
            PinnedEnterpriseInputs {
                project: "enwiki",
                generation: "20261010",
                structured_sha256: &structured_pin,
                regular_sha256: &regular_pin,
                deletion_sha256: &deletion_pin,
            },
        )
        .unwrap();
        assert_eq!(canonical.len(), 1);
        assert_eq!(canonical[0].article.key.page_id, 1);
        assert_eq!(canonical[0].article.revision.revision_id, 17);
        assert_eq!(canonical[0].categories, ["Science"]);

        let wrong_digest = "0".repeat(64);
        assert!(matches!(
            import_pinned_canonical_enterprise_with_deletions(
                Cursor::new(STRUCTURED),
                Cursor::new(REGULAR),
                Cursor::new(DELETION),
                PinnedEnterpriseInputs {
                    project: "enwiki",
                    generation: "20261010",
                    structured_sha256: &structured_pin,
                    regular_sha256: &regular_pin,
                    deletion_sha256: &wrong_digest,
                },
            ),
            Err(CanonicalDeletionPinnedError::Import(_))
        ));
    }

    #[test]
    fn rejects_modified_deletion_bytes_and_wrong_pin() {
        assert_eq!(
            import(DELETION, &pin("")),
            Err(DeletionPinnedImportError::DigestMismatch)
        );
        assert_eq!(
            import(DELETION, "bad"),
            Err(DeletionPinnedImportError::InvalidDigestPin)
        );
        let modified = DELETION.replace("20261010", "20261011");
        assert_eq!(
            import(&modified, &pin(&modified)),
            Err(DeletionPinnedImportError::InvalidRecord)
        );
    }

    #[test]
    fn rejects_duplicate_deleted_pages_and_conflict_with_live_article() {
        assert!(matches!(
            import(
                &(DELETION.to_owned() + DELETION),
                &pin(&(DELETION.to_owned() + DELETION))
            ),
            Err(DeletionPinnedImportError::DuplicateRecord)
        ));
        let conflict = DELETION.replace("\"page_id\":2", "\"page_id\":1");
        assert!(matches!(
            import(&conflict, &pin(&conflict)),
            Err(DeletionPinnedImportError::Import(_))
        ));
    }

    #[test]
    fn decoder_rejects_duplicate_page_ids_before_join() {
        let duplicate = format!("{DELETION}{DELETION}");
        assert_eq!(
            decode_pinned_deletions(
                Cursor::new(duplicate.as_bytes()),
                "enwiki",
                "20261010",
                &pin(&duplicate),
            ),
            Err(DeletionPinnedImportError::DuplicateRecord)
        );
    }

    #[test]
    fn refuses_noncanonical_or_truncated_deletion_records() {
        for bad in [
            DELETION.trim_end_matches('\n').to_owned(),
            DELETION.replace('\n', "\r\n"),
            format!("{DELETION}\n"),
            DELETION.replace("\"schema_version\":1", "\"schema_version\":2"),
            DELETION.replace("\"page_id\":2", "\"page_id\":0"),
            DELETION.replace("\"page_id\":2", "\"page_id\":2,\"page_id\":2"),
            DELETION.replace("\"page_id\":2", "\"page_id\":2,\"unexpected\":1"),
            format!("{}{}", "x".repeat(MAX_DELETION_LINE_BYTES + 1), "\n"),
        ] {
            assert!(
                import(&bad, &pin(&bad)).is_err(),
                "unexpected acceptance: {bad}"
            );
        }
    }

    fn decode(feed: &str) -> Result<Vec<DeletionMarker>, DeletionPinnedImportError> {
        decode_pinned_deletions(Cursor::new(feed), "enwiki", "20261010", &pin(feed))
    }

    #[test]
    fn deletion_feed_rejects_bare_cr_blank_lines_and_scope_or_schema_drift() {
        let cr_in_record = DELETION.replacen("{\"", "{\r\"", 1);
        let cr_before_lf = DELETION.replace('\n', "\r\n");
        let cr_separator = format!("{}\r{}", DELETION.trim_end_matches('\n'), DELETION);
        let wrong_project = DELETION.replace("enwiki", "dewiki");
        let wrong_generation = DELETION.replace("20261010", "20261001");
        for bad in [
            cr_in_record,
            cr_before_lf,
            cr_separator,
            format!("\n{DELETION}"),
            format!("{DELETION}\n{DELETION}"),
            wrong_project,
            wrong_generation,
            DELETION.replace("\"page_id\":2", "\"page_id\":9223372036854775808"),
            DELETION.replace("\"page_id\":2", "\"page_id\":-2"),
            DELETION.replace("\"page_id\":2", "\"page_id\":\"2\""),
            DELETION.replace("\"page_id\":2", "\"page\\u005fid\":2,\"page_id\":2"),
            DELETION.replace(",\"page_id\":2", ""),
            DELETION.replace("\"schema_version\":1,", ""),
            "[]\n".to_owned(),
            "{}\n".to_owned(),
        ] {
            assert!(decode(&bad).is_err(), "accepted deletion record: {bad:?}");
        }
        assert_eq!(decode(DELETION).unwrap().len(), 1);
    }

    #[test]
    fn deletion_feed_accepts_the_largest_page_id_in_any_order_but_never_a_duplicate() {
        let max = DELETION.replace("\"page_id\":2", "\"page_id\":9223372036854775807");
        assert_eq!(decode(&max).unwrap()[0].page.page_id, i64::MAX as u64);
        // Deleted-page order is the producer's; duplicates are the failure.
        let descending = DELETION.replace("\"page_id\":2", "\"page_id\":9")
            + &DELETION.replace("\"page_id\":2", "\"page_id\":3");
        assert_eq!(decode(&descending).unwrap().len(), 2);
        let repeated = DELETION.to_owned() + DELETION;
        assert_eq!(
            decode(&repeated),
            Err(DeletionPinnedImportError::DuplicateRecord)
        );
    }
}
