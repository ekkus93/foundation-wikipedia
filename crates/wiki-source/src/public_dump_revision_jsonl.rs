//! Bounded portable Rust reader for diagnostic revision-content JSONL.
//!
//! This validates output from the separately checksum-verified Python XML
//! diagnostic. It does not authenticate Wikimedia, decompress XML/bzip2,
//! establish an independent page census, render HTML, or qualify an offline pack.

use std::io::{self, BufRead};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::public_dump_census_stream::{
    audit_page_coverage_stream, CensusScope, StreamCoverageError,
};
use crate::public_dump_census_text::PageIdLines;
use crate::public_dump_coverage::PageCoverageDelta;

const MAX_RECORD_BYTES: usize = 128 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 32 * 1024 * 1024;
const MAX_RECORDS: u64 = 100_000_000;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiagnosticContentRevision {
    pub schema_version: u32,
    pub project: String,
    pub generation_id: String,
    pub page_id: u64,
    pub namespace: i32,
    pub title: String,
    pub revision_id: u64,
    pub timestamp: String,
    pub redirect_target: Option<String>,
    pub wikitext: String,
    pub wikitext_sha256: String,
}

#[derive(Debug)]
pub enum RevisionRecordError {
    Io(io::Error),
    InvalidScope,
    InvalidRecord,
    TruncatedRecord,
    OversizedRecord,
    InvalidOrder,
}

// A diagnostic revision must use the same calendar-day policy as the
// digest-verified public-dump generation it claims to belong to.
fn valid_date(value: &str) -> bool {
    crate::public_dump::valid_dump_date(value)
}

/// Reject code points forbidden in XML 1.0 even when the diagnostic
/// JSONL record and its wikitext digest are internally consistent.
fn valid_xml_text(value: &str) -> bool {
    value.chars().all(|ch| {
        matches!(ch, '\t' | '\n' | '\r')
            || (' '..='\u{d7ff}').contains(&ch)
            || ('\u{e000}'..='\u{fffd}').contains(&ch)
            || ch >= '\u{10000}'
    })
}

fn valid_title(value: &str) -> bool {
    // Match the semantic XML collector's Unicode policy exactly. A diagnostic
    // JSONL export must not reintroduce invisible or spoofed page identities.
    // Keep legitimate Persian ZWNJ and Indic ZWJ spellings readable.
    crate::public_dump_page_meta::valid_text(value, 4096) && valid_xml_text(value)
}

/// Fail-closed, streaming adapter for *already audited* diagnostic JSONL.
/// After any parse or I/O error the iterator is poisoned and yields no more
/// records. The caller must consume to EOF before publishing downstream data.
pub struct DiagnosticRevisionLines<R> {
    reader: R,
    project: String,
    generation: String,
    namespace: i32,
    previous: u64,
    count: u64,
    done: bool,
}

impl<R: BufRead> DiagnosticRevisionLines<R> {
    pub fn new(
        reader: R,
        project: &str,
        generation: &str,
        namespace: i32,
    ) -> Result<Self, RevisionRecordError> {
        if !crate::valid_wiki_project(project) || !valid_date(generation) || namespace < 0 {
            return Err(RevisionRecordError::InvalidScope);
        }
        Ok(Self {
            reader,
            project: project.into(),
            generation: generation.into(),
            namespace,
            previous: 0,
            count: 0,
            done: false,
        })
    }

    fn validate(&self, record: &DiagnosticContentRevision) -> Result<(), RevisionRecordError> {
        if record.page_id != 0 && record.page_id <= self.previous {
            return Err(RevisionRecordError::InvalidOrder);
        }
        if record.schema_version != 1
            || record.project != self.project
            || record.generation_id != self.generation
            || record.namespace != self.namespace
            || record.page_id == 0
            || record.page_id > i64::MAX as u64
            || record.revision_id == 0
            || record.revision_id > i64::MAX as u64
            || !valid_title(&record.title)
            || !crate::online_article::valid_utc_timestamp(&record.timestamp)
            // A published generation cannot contain a revision from a later day.
            || &record.timestamp[..10] > self.generation.as_str()
            || record
                .redirect_target
                .as_ref()
                .is_some_and(|s| !valid_title(s))
            // A redirect to its own title is malformed (owner decision 9).
            || record.redirect_target.as_ref().is_some_and(|target| {
                crate::public_dump_page_meta::is_self_redirect(&record.title, target)
            })

            || record.wikitext.len() > MAX_TEXT_BYTES
            || !valid_xml_text(&record.wikitext)
            || record.wikitext_sha256.len() != 64
            || format!("{:x}", Sha256::digest(record.wikitext.as_bytes())) != record.wikitext_sha256
        {
            return Err(RevisionRecordError::InvalidRecord);
        }
        if self.count >= MAX_RECORDS {
            return Err(RevisionRecordError::OversizedRecord);
        }
        Ok(())
    }
}

impl<R: BufRead> Iterator for DiagnosticRevisionLines<R> {
    type Item = Result<DiagnosticContentRevision, RevisionRecordError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let mut line = Vec::new();
        let mut interrupted = 0u8;
        loop {
            let chunk = match self.reader.fill_buf() {
                Ok(chunk) => {
                    interrupted = 0;
                    chunk
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted && interrupted < 8 => {
                    interrupted += 1;
                    continue;
                }
                Err(error) => {
                    self.done = true;
                    return Some(Err(RevisionRecordError::Io(error)));
                }
            };
            if chunk.is_empty() {
                self.done = true;
                return if line.is_empty() {
                    None
                } else {
                    Some(Err(RevisionRecordError::TruncatedRecord))
                };
            }
            let newline = chunk.iter().position(|b| *b == b'\n');
            let count = newline.unwrap_or(chunk.len());
            let size = count + usize::from(newline.is_some());
            if size > MAX_RECORD_BYTES - line.len() {
                self.done = true;
                return Some(Err(RevisionRecordError::OversizedRecord));
            }
            line.extend_from_slice(&chunk[..size]);
            self.reader.consume(size);
            if newline.is_some() {
                break;
            }
        }
        // The diagnostic export contract is LF-only JSONL. A raw CR is not
        // a valid record separator and must not be accepted as JSON whitespace.
        // An escaped \r within wikitext remains valid.
        if line.contains(&b'\r') {
            self.done = true;
            return Some(Err(RevisionRecordError::InvalidRecord));
        }
        let record: DiagnosticContentRevision = match serde_json::from_slice(&line) {
            Ok(record) => record,
            Err(_) => {
                self.done = true;
                return Some(Err(RevisionRecordError::InvalidRecord));
            }
        };
        if let Err(error) = self.validate(&record) {
            self.done = true;
            return Some(Err(error));
        }
        self.previous = record.page_id;
        self.count += 1;
        Some(Ok(record))
    }
}

/// Compare page IDs from verified diagnostic revision records against an
/// independently supplied LF-delimited census of the same project, generation
/// and namespace. The caller must separately authenticate that independence.
/// A corrupt revision record, malformed expected line or different set of IDs
/// fails closed without producing a publishable completeness receipt.
#[derive(Debug)]
pub enum DiagnosticCensusError {
    Record(RevisionRecordError),
    Coverage(StreamCoverageError),
}

pub fn audit_revision_content_census<E: BufRead, O: BufRead>(
    expected: E,
    observed: O,
    scope: CensusScope<'_>,
) -> Result<PageCoverageDelta, DiagnosticCensusError> {
    let observed_records =
        DiagnosticRevisionLines::new(observed, scope.project, scope.generation, scope.namespace)
            .map_err(DiagnosticCensusError::Record)?;
    let observed_ids = observed_records.map(|item| {
        item.map(|record| record.page_id)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, format!("{error:?}")))
    });
    audit_page_coverage_stream(scope, PageIdLines::new(expected), scope, observed_ids)
        .map_err(DiagnosticCensusError::Coverage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufReader, Cursor};

    fn record(page_id: u64, text: &str) -> String {
        let row = serde_json::json!({
            "schema_version": 1,
            "project": "enwiki",
            "generation_id": "2026-10-01",
            "page_id": page_id,
            "namespace": 0,
            "title": "München",
            "revision_id": page_id + 300,
            "timestamp": "2026-10-01T12:30:00Z",
            "redirect_target": null,
            "wikitext": text,
            "wikitext_sha256": format!("{:x}", Sha256::digest(text.as_bytes())),
        });
        format!("{row}\n")
    }

    fn parse(bytes: &[u8]) -> Result<Vec<DiagnosticContentRevision>, RevisionRecordError> {
        let input = BufReader::with_capacity(3, Cursor::new(bytes));
        DiagnosticRevisionLines::new(input, "enwiki", "2026-10-01", 0)?.collect()
    }

    struct InterruptingReader<R> {
        inner: R,
        remaining: usize,
    }

    impl<R: io::Read> io::Read for InterruptingReader<R> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.inner.read(buf)
        }
    }

    impl<R: BufRead> BufRead for InterruptingReader<R> {
        fn fill_buf(&mut self) -> io::Result<&[u8]> {
            if self.remaining > 0 {
                self.remaining -= 1;
                return Err(io::ErrorKind::Interrupted.into());
            }
            self.inner.fill_buf()
        }

        fn consume(&mut self, amount: usize) {
            self.inner.consume(amount);
        }
    }

    #[test]
    fn retries_bounded_interrupted_reads_without_losing_revision_records() {
        let mut recovered = DiagnosticRevisionLines::new(
            InterruptingReader {
                inner: Cursor::new(record(1, "Recovered").into_bytes()),
                remaining: 2,
            },
            "enwiki",
            "2026-10-01",
            0,
        )
        .unwrap();
        assert_eq!(recovered.next().unwrap().unwrap().page_id, 1);
        assert!(recovered.next().is_none());

        let mut failed = DiagnosticRevisionLines::new(
            InterruptingReader {
                inner: Cursor::new(record(1, "Unreachable").into_bytes()),
                remaining: 9,
            },
            "enwiki",
            "2026-10-01",
            0,
        )
        .unwrap();
        assert!(matches!(
            failed.next(),
            Some(Err(RevisionRecordError::Io(error)))
                if error.kind() == io::ErrorKind::Interrupted
        ));
        assert!(failed.next().is_none());
    }

    #[test]
    fn accepts_scoped_unicode_records_from_tiny_read_buffers() {
        let joined = record(1, "München & 日本語") + &record(42, "== Mathematics ==");
        let rows = parse(joined.as_bytes()).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].wikitext, "München & 日本語");
        assert_eq!(rows[1].page_id, 42);
    }

    #[test]
    fn rejects_xml_forbidden_wikitext_even_with_matching_digest() {
        for invalid in ["contains\u{0}nul", "control\u{1}", "noncharacter\u{fffe}"] {
            let mut lines = DiagnosticRevisionLines::new(
                Cursor::new(record(1, invalid).into_bytes()),
                "enwiki",
                "2026-10-01",
                0,
            )
            .unwrap();
            assert!(matches!(
                lines.next(),
                Some(Err(RevisionRecordError::InvalidRecord))
            ));
            assert!(lines.next().is_none());
        }
        assert_eq!(
            parse(record(1, "line one\\nline two\\tvalue").as_bytes())
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn rejects_xml_forbidden_page_titles_and_redirect_targets() {
        for field in ["title", "redirect_target"] {
            for invalid in ["Invalid\u{fffe}", "Invalid\u{ffff}"] {
                let mut row: serde_json::Value = serde_json::from_str(&record(1, "Valid")).unwrap();
                row[field] = serde_json::json!(invalid);
                let input = format!("{row}\n");
                let mut lines = DiagnosticRevisionLines::new(
                    Cursor::new(input.into_bytes()),
                    "enwiki",
                    "2026-10-01",
                    0,
                )
                .unwrap();
                assert!(
                    matches!(lines.next(), Some(Err(RevisionRecordError::InvalidRecord))),
                    "{field} accepted an XML-forbidden character"
                );
                assert!(lines.next().is_none());
            }
        }

        let mut row: serde_json::Value = serde_json::from_str(&record(1, "Valid")).unwrap();
        row["title"] = serde_json::json!("München — 日本語");
        row["redirect_target"] = serde_json::json!("東京");
        let input = format!("{row}\n");
        assert_eq!(parse(input.as_bytes()).unwrap().len(), 1);
    }

    #[test]
    fn a_redirect_to_its_own_title_is_rejected_as_malformed() {
        // Owner decision 9 (REM-011.2).
        let baseline: serde_json::Value =
            serde_json::from_str(&record(1, "#REDIRECT [[x]]")).unwrap();
        for (title, target) in [
            ("München", "München"),
            ("Right angle", "Right_angle"),
            ("right angle", "Right angle"),
        ] {
            let mut row = baseline.clone();
            row["title"] = serde_json::json!(title);
            row["redirect_target"] = serde_json::json!(target);
            let input = format!("{row}\n");
            assert!(
                matches!(
                    parse(input.as_bytes()),
                    Err(RevisionRecordError::InvalidRecord)
                ),
                "{title} -> {target}"
            );
        }
        let mut row = baseline.clone();
        row["redirect_target"] = serde_json::json!("Munich");
        assert_eq!(parse(format!("{row}\n").as_bytes()).unwrap().len(), 1);
    }

    #[test]
    fn diagnostic_titles_and_redirects_match_xml_unicode_identity_policy() {
        let baseline: serde_json::Value =
            serde_json::from_str(&record(1, "Valid wikitext")).unwrap();
        for field in ["title", "redirect_target"] {
            for rejected in [
                "A\u{200b}B",
                "A\u{202e}B",
                "A\u{2060}B",
                "A\u{feff}B",
                "A\u{1fffe}B",
                "A\u{10ffff}B",
            ] {
                let mut row = baseline.clone();
                row[field] = serde_json::json!(rejected);
                let input = format!("{row}\n");
                let mut reader = DiagnosticRevisionLines::new(
                    Cursor::new(input.as_bytes()),
                    "enwiki",
                    "2026-10-01",
                    0,
                )
                .unwrap();
                assert!(
                    matches!(reader.next(), Some(Err(RevisionRecordError::InvalidRecord))),
                    "{field} accepted forbidden label: {rejected:?}"
                );
                assert!(reader.next().is_none(), "invalid record must poison reader");
            }
            for accepted in ["می‌روم", "क्‍ष", "العربية", "עברית", "日本語"]
            {
                let mut row = baseline.clone();
                row[field] = serde_json::json!(accepted);
                let input = format!("{row}\n");
                let rows = parse(input.as_bytes()).unwrap();
                assert_eq!(rows.len(), 1, "{field}: {accepted}");
            }
        }
    }

    #[test]
    fn fails_closed_on_corrupt_revision_content_and_duplicate_fields() {
        let valid = record(1, "Sample");
        for bad in [
            valid.replace("enwiki", "dewiki"),
            valid.replace("\"page_id\":1", "\"page_id\":0"),
            valid.replace("\"page_id\":1", "\"page_id\":1,\"page_id\":1"),
            valid.replace("2026-10-01T12:30:00Z", "2026-02-30T12:30:00Z"),
            valid.replace("2026-10-01T12:30:00Z", "2026-10-01T24:30:00Z"),
            valid.replace("2026-10-01T12:30:00Z", "2026-10-01T12:60:00Z"),
            valid.replace("\"schema_version\":1", "\"schema_version\":2"),
            valid.replace("\"wikitext\":\"Sample\"", "\"wikitext\":\"Tampered\""),
            valid.replace("\"namespace\":0", "\"namespace\":1"),
            valid.replace("\"title\":\"München\"", "\"title\":\"Bad\\nTitle\""),
            format!("{}{}", valid, record(1, "Again")),
            valid.replace('\n', "\r\n"),
            valid.trim_end_matches('\n').into(),
        ] {
            let mut reader = DiagnosticRevisionLines::new(
                BufReader::new(Cursor::new(bad.as_bytes())),
                "enwiki",
                "2026-10-01",
                0,
            )
            .unwrap();

            assert!(reader.any(|row| row.is_err()), "failed to reject: {bad}");
        }
    }

    #[test]
    fn diagnostic_generation_date_matches_the_public_dump_calendar_policy() {
        for date in ["2024-02-29", "2000-02-29", "2026-10-01"] {
            assert!(DiagnosticRevisionLines::new(Cursor::new(b""), "enwiki", date, 0).is_ok());
        }
        for date in [
            "2025-02-29",
            "1900-02-29",
            "2026-11-31",
            "0000-01-01",
            "2026/10/01",
        ] {
            assert!(matches!(
                DiagnosticRevisionLines::new(Cursor::new(b""), "enwiki", date, 0),
                Err(RevisionRecordError::InvalidScope)
            ));
        }
    }

    #[test]
    fn rejects_revisions_dated_after_the_pinned_publication_day() {
        for future in ["2026-10-02T00:00:00Z", "2027-01-01T00:00:00Z"] {
            let input = record(1, "Valid").replace("2026-10-01T12:30:00Z", future);
            let mut lines = DiagnosticRevisionLines::new(
                Cursor::new(input.as_bytes()),
                "enwiki",
                "2026-10-01",
                0,
            )
            .unwrap();
            assert!(matches!(
                lines.next(),
                Some(Err(RevisionRecordError::InvalidRecord))
            ));
            assert!(lines.next().is_none());
        }

        let earlier = record(1, "Valid").replace("2026-10-01T12:30:00Z", "2026-09-30T23:59:59Z");
        assert_eq!(parse(earlier.as_bytes()).unwrap().len(), 1);
        assert_eq!(parse(record(1, "Valid").as_bytes()).unwrap().len(), 1);
    }

    #[test]
    fn classifies_out_of_order_records_and_poisoned_iteration() {
        let input = record(42, "First") + &record(41, "Out of order") + &record(43, "Later");
        let mut lines = DiagnosticRevisionLines::new(
            BufReader::with_capacity(3, Cursor::new(input.as_bytes())),
            "enwiki",
            "2026-10-01",
            0,
        )
        .unwrap();
        assert_eq!(lines.next().unwrap().unwrap().page_id, 42);
        assert!(matches!(
            lines.next(),
            Some(Err(RevisionRecordError::InvalidOrder))
        ));
        assert!(lines.next().is_none());

        let input = record(42, "First") + &record(42, "Duplicate");
        let mut lines =
            DiagnosticRevisionLines::new(Cursor::new(input.as_bytes()), "enwiki", "2026-10-01", 0)
                .unwrap();
        assert!(lines.next().unwrap().is_ok());
        assert!(matches!(
            lines.next(),
            Some(Err(RevisionRecordError::InvalidOrder))
        ));
        assert!(lines.next().is_none());
    }

    #[test]
    fn reconciles_revision_records_with_an_independently_supplied_id_stream() {
        let observed = record(1, "First") + &record(42, "Second");
        let scope = CensusScope {
            project: "enwiki",
            generation: "2026-10-01",
            namespace: 0,
        };
        let equal = audit_revision_content_census(
            Cursor::new(b"1\n42\n"),
            Cursor::new(observed.as_bytes()),
            scope,
        )
        .unwrap();
        assert_eq!((equal.expected_count, equal.observed_count), (2, 2));

        for expected in [&b"1\n41\n"[..], b"1\n", b"1\n42", b"42\n1\n"] {
            assert!(audit_revision_content_census(
                Cursor::new(expected),
                Cursor::new(observed.as_bytes()),
                scope,
            )
            .is_err());
        }
        let corrupted = observed.replace("\"wikitext\":\"Second\"", "\"wikitext\":\"Changed\"");
        assert!(audit_revision_content_census(
            Cursor::new(b"1\n42\n"),
            Cursor::new(corrupted.as_bytes()),
            scope,
        )
        .is_err());
    }

    #[test]
    fn rejects_invalid_expected_scope_and_trailing_record() {
        assert!(DiagnosticRevisionLines::new(Cursor::new(b""), "ENwiki", "2026-10-01", 0).is_err());
        for project in ["_enwiki", "enwiki_", "123wiki", "___"] {
            assert!(
                DiagnosticRevisionLines::new(Cursor::new(b""), project, "2026-10-01", 0).is_err()
            );
        }
        assert!(DiagnosticRevisionLines::new(Cursor::new(b""), "enwiki", "2026-02-30", 0).is_err());
        assert!(
            DiagnosticRevisionLines::new(Cursor::new(b""), "enwiki", "2026-10-01", -1).is_err()
        );
        let mut lines = DiagnosticRevisionLines::new(
            Cursor::new(record(1, "Valid").as_bytes().to_vec()),
            "enwiki",
            "2026-10-01",
            0,
        )
        .unwrap();
        assert!(lines.next().unwrap().is_ok());
        assert!(lines.next().is_none());
    }

    fn first_error(input: &str) -> Option<RevisionRecordError> {
        let mut lines = DiagnosticRevisionLines::new(
            Cursor::new(input.as_bytes().to_vec()),
            "enwiki",
            "2026-10-01",
            0,
        )
        .unwrap();
        let outcome = lines.find_map(|row| row.err());
        if outcome.is_some() {
            assert!(lines.next().is_none(), "error must poison the reader");
        }
        outcome
    }

    #[test]
    fn bare_cr_anywhere_in_a_record_is_rejected_but_escaped_cr_text_is_kept() {
        let valid = record(1, "Sample");
        // CR as JSON whitespace between tokens, before the LF, as the only
        // separator, and inside a string are all outside the LF-only contract.
        for bad in [
            valid.replacen("{\"", "{\r\"", 1),
            valid.replacen(",\"", ",\r\"", 1),
            valid.replace('\n', "\r"),
            valid.replacen("Sample", "Sam\rple", 1),
            format!("{}\r{}", valid.trim_end_matches('\n'), record(2, "Next")),
        ] {
            assert!(
                matches!(
                    first_error(&bad),
                    Some(RevisionRecordError::InvalidRecord | RevisionRecordError::TruncatedRecord)
                ),
                "accepted a bare CR: {bad:?}"
            );
        }
        // A CR that is part of the wikitext travels as the JSON escape \r.
        let rows = parse(record(1, "line\rone\r\ntwo").as_bytes()).unwrap();
        assert_eq!(rows[0].wikitext, "line\rone\r\ntwo");
    }

    #[test]
    fn blank_and_whitespace_only_lines_are_not_skipped() {
        let valid = record(1, "Sample");
        for bad in [
            format!("\n{valid}"),
            format!("{valid}\n"),
            format!("{valid} \n"),
            format!("{valid}\t\n"),
        ] {
            assert!(
                matches!(first_error(&bad), Some(RevisionRecordError::InvalidRecord)),
                "tolerated blank/whitespace line: {bad:?}"
            );
        }
    }

    #[test]
    fn schema_drift_in_fields_types_and_digest_encoding_fails_closed() {
        let base: serde_json::Value = serde_json::from_str(&record(1, "Sample")).unwrap();
        let fields: Vec<String> = base.as_object().unwrap().keys().cloned().collect();
        assert_eq!(fields.len(), 11);
        for field in &fields {
            let mut missing = base.clone();
            missing.as_object_mut().unwrap().remove(field);
            let input = format!("{missing}\n");
            let expect_ok = field == "redirect_target";
            assert_eq!(
                first_error(&input).is_none(),
                expect_ok,
                "missing {field} (only the optional redirect may be omitted)"
            );
        }
        let mut renamed = base.clone();
        renamed["extra_field"] = serde_json::json!(1);
        let mut variants = vec![renamed];
        for (field, value) in [
            ("schema_version", serde_json::json!(0)),
            ("schema_version", serde_json::json!("1")),
            ("schema_version", serde_json::json!(1.5)),
            ("schema_version", serde_json::json!(null)),
            ("page_id", serde_json::json!("1")),
            ("page_id", serde_json::json!(-1)),
            ("page_id", serde_json::json!(1.5)),
            ("page_id", serde_json::json!(i64::MAX as u64 + 1)),
            ("revision_id", serde_json::json!(0)),
            ("revision_id", serde_json::json!(i64::MAX as u64 + 1)),
            ("namespace", serde_json::json!(-1)),
            ("namespace", serde_json::json!("0")),
            ("title", serde_json::json!(null)),
            ("title", serde_json::json!("")),
            ("title", serde_json::json!(5)),
            ("timestamp", serde_json::json!(null)),
            ("redirect_target", serde_json::json!(7)),
            ("redirect_target", serde_json::json!("")),
            ("wikitext", serde_json::json!(null)),
            ("wikitext_sha256", serde_json::json!(null)),
            ("wikitext_sha256", serde_json::json!("")),
            (
                "wikitext_sha256",
                serde_json::json!(format!("{:x}", Sha256::digest(b"Sample")).to_uppercase()),
            ),
            (
                "wikitext_sha256",
                serde_json::json!(format!("{:x}x", Sha256::digest(b"Sample"))),
            ),
        ] {
            let mut row = base.clone();
            row[field] = value;
            variants.push(row);
        }
        for row in variants {
            let input = format!("{row}\n");
            assert!(first_error(&input).is_some(), "accepted drift: {input}");
        }
        // A non-object top level and a trailing second value on one line.
        for bad in ["[]\n", "null\n", "{}\n", &format!("{} {}\n", base, base)] {
            assert!(first_error(bad).is_some(), "accepted {bad}");
        }
    }

    #[test]
    fn duplicate_keys_are_rejected_for_every_field_including_escaped_spellings() {
        let valid = record(1, "Sample");
        for (needle, duplicate) in [
            (
                "\"project\":\"enwiki\"",
                "\"project\":\"enwiki\",\"project\":\"dewiki\"",
            ),
            ("\"page_id\":1", "\"page_id\":1,\"page_id\":2"),
            ("\"page_id\":1", "\"page_id\":1,\"page\\u005fid\":1"),
            (
                "\"wikitext\":\"Sample\"",
                "\"wikitext\":\"Sample\",\"wikitext\":\"Sample\"",
            ),
            (
                "\"redirect_target\":null",
                "\"redirect_target\":null,\"redirect_target\":null",
            ),
            (
                "\"timestamp\"",
                "\"timestamp\":\"2026-10-01T00:00:00Z\",\"timestamp\"",
            ),
        ] {
            assert!(valid.contains(needle), "{needle}");
            let bad = valid.replacen(needle, duplicate, 1);
            assert!(
                matches!(first_error(&bad), Some(RevisionRecordError::InvalidRecord)),
                "accepted duplicate: {bad}"
            );
        }
    }

    #[test]
    fn timestamps_use_the_canonical_calendar_form_and_the_publication_day_bound() {
        let at = |stamp: &str| record(1, "Valid").replace("2026-10-01T12:30:00Z", stamp);
        for rejected in [
            "2026-10-01t12:30:00z",
            "2026-10-01 12:30:00Z",
            "2026-10-01T12:30:00",
            "2026-10-01T12:30:00.000Z",
            "2026-10-01T12:30:00+00:00",
            "2026-10-01T23:59:60Z",
            "2026-13-01T00:00:00Z",
            "2026-00-10T00:00:00Z",
            "2026-09-31T00:00:00Z",
            "2025-02-29T00:00:00Z",
            "1900-02-29T00:00:00Z",
            "0000-01-01T00:00:00Z",
            "2026-10-00T00:00:00Z",
            "2026-1-01T00:00:00Z",
            "",
        ] {
            assert!(
                matches!(
                    first_error(&at(rejected)),
                    Some(RevisionRecordError::InvalidRecord)
                ),
                "accepted timestamp {rejected:?}"
            );
        }
        // Leap days are real calendar days, and the publication-day bound is
        // inclusive of the whole generation day.
        let leap = record(1, "Valid").replace("2026-10-01T12:30:00Z", "2024-02-29T23:59:59Z");
        assert_eq!(parse(leap.as_bytes()).unwrap().len(), 1);
        assert_eq!(
            parse(at("2026-10-01T23:59:59Z").as_bytes()).unwrap().len(),
            1
        );
        assert!(first_error(&at("2026-10-02T00:00:00Z")).is_some());
        // A leap-day generation accepts its own leap-day revisions only.
        let generation = "2024-02-29";
        let row = record(1, "Valid")
            .replace("2026-10-01T12:30:00Z", "2024-02-29T10:00:00Z")
            .replace(
                "\"generation_id\":\"2026-10-01\"",
                "\"generation_id\":\"2024-02-29\"",
            );
        let rows: Result<Vec<_>, _> = DiagnosticRevisionLines::new(
            Cursor::new(row.as_bytes().to_vec()),
            "enwiki",
            generation,
            0,
        )
        .unwrap()
        .collect();
        assert_eq!(rows.unwrap().len(), 1);
    }

    #[test]
    fn a_recreated_page_id_with_a_new_revision_is_a_duplicate_not_an_update() {
        // Deleted-then-recreated pages can surface as the same page ID with a
        // different revision; a single-snapshot export must not carry both.
        let recreated = record(7, "Original")
            + &record(7, "Recreated").replace("\"revision_id\":307", "\"revision_id\":900");
        assert!(matches!(
            first_error(&recreated),
            Some(RevisionRecordError::InvalidOrder)
        ));
        // Page 6 is absent (deleted); a gap in IDs is not an error.
        let gap = record(5, "Five") + &record(7, "Seven");
        assert_eq!(parse(gap.as_bytes()).unwrap().len(), 2);
        // A record from a different generation or project cannot be spliced in.
        let foreign = record(5, "Five")
            + &record(6, "Six").replace(
                "\"generation_id\":\"2026-10-01\"",
                "\"generation_id\":\"2026-09-01\"",
            );
        assert!(matches!(
            first_error(&foreign),
            Some(RevisionRecordError::InvalidRecord)
        ));
    }
}
