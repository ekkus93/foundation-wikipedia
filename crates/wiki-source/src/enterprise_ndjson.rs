//! Bounded, line-attributed import of Wikimedia Enterprise NDJSON companions.
//! Never silently skip corrupt records or join different page revisions.

use std::collections::BTreeSet;
use std::io::{BufRead, Read};

use crate::enterprise::{
    join_enterprise_batch, parse_regular_companion_complete, parse_structured_article,
    EnterpriseError, JoinedEnterpriseArticle, RegularArticleCompanion, StructuredArticle,
    MAX_ENTERPRISE_RECORD_BYTES,
};
use crate::join::{DeletionMarker, PageKey};

/// An import chunk must remain bounded even if an upstream file is enormous.
/// Callers can partition verified snapshots into independently staged chunks.
pub const MAX_BATCH_RECORDS: usize = 10_000;
pub const MAX_BATCH_BYTES: usize = 64 * 1024 * 1024;
/// Deletion feeds are partitioned with the same budget as live article batches.
pub const MAX_BATCH_TOMBSTONES: usize = MAX_BATCH_RECORDS;

/// Conservative generation identifier contract shared by both live component
/// imports and their independently pinned deletion-evidence decoder.
pub(crate) fn valid_generation_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 255
        && !value.starts_with('.')
        && !value.ends_with('.')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputKind {
    Structured,
    Regular,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatchImportError {
    Io {
        kind: InputKind,
        line: usize,
    },
    InvalidUtf8 {
        kind: InputKind,
        line: usize,
    },
    EmptyLine {
        kind: InputKind,
        line: usize,
    },
    /// A CR anywhere in a record (the input is LF-only).
    InvalidLineEnding {
        kind: InputKind,
        line: usize,
    },
    OversizedRecord {
        kind: InputKind,
        line: usize,
    },
    TooManyRecords {
        kind: InputKind,
        limit: usize,
    },
    TooManyBytes {
        kind: InputKind,
        limit: usize,
    },
    Parse {
        kind: InputKind,
        line: usize,
        error: EnterpriseError,
    },
    Join(EnterpriseError),
    TooManyTombstones {
        limit: usize,
    },
}

fn reject_oversized_tombstone_batch(count: usize) -> Result<(), BatchImportError> {
    if count > MAX_BATCH_TOMBSTONES {
        return Err(BatchImportError::TooManyTombstones {
            limit: MAX_BATCH_TOMBSTONES,
        });
    }
    Ok(())
}

fn parse_lines<R: BufRead, T>(
    mut reader: R,
    kind: InputKind,
    mut parse: impl FnMut(&str) -> Result<T, EnterpriseError>,
) -> Result<Vec<T>, BatchImportError> {
    let mut result = Vec::new();
    let mut line_number = 0usize;
    let mut total_bytes = 0usize;
    loop {
        let mut bytes = Vec::new();
        // Bound allocation even for an attacker-controlled line without a newline.
        let count = (&mut reader)
            .take((MAX_ENTERPRISE_RECORD_BYTES + 2) as u64)
            .read_until(b'\n', &mut bytes)
            .map_err(|_| BatchImportError::Io {
                kind,
                line: line_number + 1,
            })?;
        if count == 0 {
            break;
        }
        total_bytes = total_bytes
            .checked_add(count)
            .ok_or(BatchImportError::TooManyBytes {
                kind,
                limit: MAX_BATCH_BYTES,
            })?;
        if total_bytes > MAX_BATCH_BYTES {
            return Err(BatchImportError::TooManyBytes {
                kind,
                limit: MAX_BATCH_BYTES,
            });
        }
        line_number += 1;
        if result.len() == MAX_BATCH_RECORDS {
            return Err(BatchImportError::TooManyRecords {
                kind,
                limit: MAX_BATCH_RECORDS,
            });
        }
        if bytes.last() == Some(&b'\n') {
            bytes.pop();
        }
        if bytes.len() > MAX_ENTERPRISE_RECORD_BYTES {
            return Err(BatchImportError::OversizedRecord {
                kind,
                line: line_number,
            });
        }
        // LF-only like every other input (owner decision 8): a CR anywhere,
        // including a CRLF terminator, is not JSON whitespace here.
        if bytes.contains(&b'\r') {
            return Err(BatchImportError::InvalidLineEnding {
                kind,
                line: line_number,
            });
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| BatchImportError::InvalidUtf8 {
            kind,
            line: line_number,
        })?;
        if text.trim().is_empty() {
            return Err(BatchImportError::EmptyLine {
                kind,
                line: line_number,
            });
        }
        result.push(parse(text).map_err(|error| BatchImportError::Parse {
            kind,
            line: line_number,
            error,
        })?);
    }
    Ok(result)
}

/// Read two independently verified Enterprise NDJSON components, then perform
/// an all-or-nothing project/page/revision/generation join. Deletion markers
/// are supplied from the verified generation's deletion feed. No output is
/// returned when any line, component, or tombstone conflicts.
pub fn join_enterprise_ndjson<S: BufRead, R: BufRead>(
    structured: S,
    regular: R,
    generation_id: &str,
    deleted: Vec<PageKey>,
) -> Result<Vec<JoinedEnterpriseArticle>, BatchImportError> {
    if !valid_generation_id(generation_id) {
        return Err(BatchImportError::Join(EnterpriseError::InvalidGeneration));
    }
    // Fail before parsing source bytes or allocating a tombstone lookup table.
    reject_oversized_tombstone_batch(deleted.len())?;
    let structured: Vec<StructuredArticle> =
        parse_lines(structured, InputKind::Structured, |line| {
            parse_structured_article(line, generation_id)
        })?;
    let regular: Vec<RegularArticleCompanion> = parse_lines(regular, InputKind::Regular, |line| {
        parse_regular_companion_complete(line, generation_id)
    })?;
    join_enterprise_batch(structured, regular, deleted).map_err(BatchImportError::Join)
}

/// Import an Enterprise NDJSON batch with an explicit authoritative project
/// and generation for BOTH live components and deletion evidence.
///
/// The legacy PageKey-only overload remains for compatibility, but must not
/// be used as proof of same-generation deletion. This API cannot authenticate
/// a caller-provided deletion feed or source generation by itself.
pub fn join_enterprise_ndjson_scoped<S: BufRead, R: BufRead>(
    structured: S,
    regular: R,
    project: &str,
    generation_id: &str,
    deleted: Vec<DeletionMarker>,
) -> Result<Vec<JoinedEnterpriseArticle>, BatchImportError> {
    // Use the same conservative project identity accepted by source manifests
    // and pinned official dump URLs, before reading untrusted source bytes.
    if !crate::valid_wiki_project(project) {
        return Err(BatchImportError::Join(EnterpriseError::InvalidIdentity));
    }
    if !valid_generation_id(generation_id) {
        return Err(BatchImportError::Join(EnterpriseError::InvalidGeneration));
    }
    reject_oversized_tombstone_batch(deleted.len())?;
    let mut seen = BTreeSet::new();
    let mut tombstones = Vec::with_capacity(deleted.len());
    for marker in deleted {
        if marker.page.page_id == 0
            || marker.page.page_id > i64::MAX as u64
            || marker.page.project != project
        {
            return Err(BatchImportError::Join(EnterpriseError::InvalidIdentity));
        }
        if marker.generation_id != generation_id {
            return Err(BatchImportError::Join(EnterpriseError::GenerationMismatch));
        }
        if !seen.insert(marker.page.clone()) {
            return Err(BatchImportError::Join(EnterpriseError::DuplicateTombstone(
                marker.page,
            )));
        }
        tombstones.push(marker.page);
    }
    let joined = join_enterprise_ndjson(structured, regular, generation_id, tombstones)?;
    if joined
        .iter()
        .any(|record| record.structured.page.project != project)
    {
        return Err(BatchImportError::Join(EnterpriseError::IdentityMismatch));
    }
    Ok(joined)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn structured(page: u64, revision: u64) -> String {
        format!(
            r#"{{"name":"Example","identifier":{page},"version":{{"identifier":{revision}}},"is_part_of":{{"identifier":"enwiki"}},"in_language":{{"identifier":"en"}},"namespace":{{"identifier":0}},"date_modified":"2026-10-10T00:00:00Z"}}"#
        )
    }

    fn regular(page: u64, revision: u64) -> String {
        format!(
            r#"{{"name":"Example","identifier":{page},"version":{{"identifier":{revision}}},"is_part_of":{{"identifier":"enwiki"}},"in_language":{{"identifier":"en"}},"namespace":{{"identifier":0}},"date_modified":"2026-10-10T00:00:00Z","article_body":{{"html":"<article>Example</article>"}},"categories":[{{"name":"Science"}}],"redirects":[]}}"#
        )
    }

    #[test]
    fn scoped_tombstones_reject_page_id_overflow_before_source_parsing() {
        for page_id in [0, i64::MAX as u64 + 1, u64::MAX] {
            let tombstone = DeletionMarker {
                page: PageKey {
                    project: "enwiki".into(),
                    page_id,
                },
                generation_id: "20261010".into(),
            };
            assert_eq!(
                join_enterprise_ndjson_scoped(
                    Cursor::new(vec![0xff]),
                    Cursor::new(vec![0xff]),
                    "enwiki",
                    "20261010",
                    vec![tombstone],
                ),
                Err(BatchImportError::Join(EnterpriseError::InvalidIdentity))
            );
        }
    }

    #[test]
    fn refuses_oversized_deletion_feed_before_parsing_or_joining() {
        let deleted = (1..=(MAX_BATCH_TOMBSTONES as u64 + 1))
            .map(|page_id| PageKey {
                project: "enwiki".into(),
                page_id,
            })
            .collect::<Vec<_>>();
        let expected = Err(BatchImportError::TooManyTombstones {
            limit: MAX_BATCH_TOMBSTONES,
        });
        // The malformed bytes would fail parsing if the cap did not run first.
        assert_eq!(
            join_enterprise_ndjson(
                Cursor::new(vec![0xff]),
                Cursor::new(vec![0xff]),
                "20261010",
                deleted.clone(),
            ),
            expected
        );
        let scoped = deleted
            .into_iter()
            .map(|page| DeletionMarker {
                page,
                generation_id: "20261010".into(),
            })
            .collect();
        assert_eq!(
            join_enterprise_ndjson_scoped(
                Cursor::new(vec![0xff]),
                Cursor::new(vec![0xff]),
                "enwiki",
                "20261010",
                scoped,
            ),
            Err(BatchImportError::TooManyTombstones {
                limit: MAX_BATCH_TOMBSTONES,
            })
        );
    }

    #[test]
    fn rejects_cr_anywhere_in_a_record_like_every_other_input() {
        // Owner decision 8 (REM-011.2): live Enterprise NDJSON is LF-only.
        let join = |s: String, r: String| {
            join_enterprise_ndjson(Cursor::new(s), Cursor::new(r), "20261010", vec![])
        };
        let ok_s = format!("{}\n", structured(1, 17));
        let ok_r = format!("{}\n", regular(1, 17));
        assert!(join(ok_s.clone(), ok_r.clone()).is_ok());
        // CRLF terminator.
        let crlf = format!("{}\r\n", structured(1, 17));
        assert_eq!(
            join(crlf, ok_r.clone()).unwrap_err(),
            BatchImportError::InvalidLineEnding {
                kind: InputKind::Structured,
                line: 1
            }
        );
        // A bare CR as JSON whitespace inside the record.
        let inner = format!("{}\n", structured(1, 17).replacen('{', "{\r", 1));
        assert_eq!(
            join(inner, ok_r.clone()).unwrap_err(),
            BatchImportError::InvalidLineEnding {
                kind: InputKind::Structured,
                line: 1
            }
        );
        let inner_regular = format!("{}\n", regular(1, 17).replacen('{', "{\r", 1));
        assert_eq!(
            join(ok_s.clone(), inner_regular).unwrap_err(),
            BatchImportError::InvalidLineEnding {
                kind: InputKind::Regular,
                line: 1
            }
        );
        // A CR on the unterminated final line is rejected too.
        let last = format!("{}\n{}\r", structured(2, 18), structured(1, 17));
        assert!(matches!(
            join(last, ok_r).unwrap_err(),
            BatchImportError::InvalidLineEnding { line: 2, .. }
        ));
    }

    #[test]
    fn joins_out_of_order_lf_and_no_final_newline() {
        let s = format!("{}\n{}", structured(2, 18), structured(1, 17));
        let r = format!("{}\n{}\n", regular(1, 17), regular(2, 18));
        let joined =
            join_enterprise_ndjson(Cursor::new(s), Cursor::new(r), "20261010", vec![]).unwrap();
        assert_eq!(
            joined
                .iter()
                .map(|a| a.structured.page.page_id)
                .collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(joined[0].categories, ["Science"]);
    }

    #[test]
    fn refuses_revision_mismatch_and_duplicate_page() {
        let error = join_enterprise_ndjson(
            Cursor::new(structured(1, 17)),
            Cursor::new(regular(1, 18)),
            "20261010",
            vec![],
        )
        .unwrap_err();
        assert_eq!(
            error,
            BatchImportError::Join(EnterpriseError::RevisionMismatch)
        );
        let error = join_enterprise_ndjson(
            Cursor::new(format!("{}\n{}", structured(1, 17), structured(1, 17))),
            Cursor::new(regular(1, 17)),
            "20261010",
            vec![],
        )
        .unwrap_err();
        assert_eq!(
            error,
            BatchImportError::Join(EnterpriseError::DuplicateStructured(PageKey {
                project: "enwiki".into(),
                page_id: 1,
            }))
        );
    }

    #[test]
    fn reports_exact_bad_line_without_skipping_it() {
        let s = format!("{}\n{{not-json}}\n", structured(1, 17));
        let error = join_enterprise_ndjson(
            Cursor::new(s),
            Cursor::new(regular(1, 17)),
            "20261010",
            vec![],
        )
        .unwrap_err();
        assert_eq!(
            error,
            BatchImportError::Parse {
                kind: InputKind::Structured,
                line: 2,
                error: EnterpriseError::InvalidJson,
            }
        );
        let error = join_enterprise_ndjson(
            Cursor::new(format!("{}\n\n", structured(1, 17))),
            Cursor::new(regular(1, 17)),
            "20261010",
            vec![],
        )
        .unwrap_err();
        assert_eq!(
            error,
            BatchImportError::EmptyLine {
                kind: InputKind::Structured,
                line: 2,
            }
        );
    }

    #[test]
    fn rejects_oversized_lines_without_reading_unbounded_input() {
        let mut input = vec![b'x'; MAX_ENTERPRISE_RECORD_BYTES + 1];
        input.push(b'\n');
        let error = join_enterprise_ndjson(
            Cursor::new(input),
            Cursor::new(Vec::<u8>::new()),
            "20261010",
            vec![],
        )
        .unwrap_err();
        assert_eq!(
            error,
            BatchImportError::OversizedRecord {
                kind: InputKind::Structured,
                line: 1,
            }
        );
    }

    #[test]
    fn caps_batch_size_before_accepting_an_extra_record() {
        let mut input = String::new();
        let article = structured(1, 17);
        for _ in 0..=MAX_BATCH_RECORDS {
            input.push_str(&article);
            input.push('\n');
        }
        let error = join_enterprise_ndjson(
            Cursor::new(input),
            Cursor::new(Vec::<u8>::new()),
            "20261010",
            vec![],
        )
        .unwrap_err();
        assert_eq!(
            error,
            BatchImportError::TooManyRecords {
                kind: InputKind::Structured,
                limit: MAX_BATCH_RECORDS,
            }
        );
    }

    #[test]
    fn rejects_unsafe_generation_labels_before_parsing() {
        for generation in [
            "../outside",
            "a/b",
            ".hidden",
            "trailing.",
            "a b",
            "a".repeat(256).as_str(),
        ] {
            let result = join_enterprise_ndjson(
                Cursor::new(structured(1, 17)),
                Cursor::new(regular(1, 17)),
                generation,
                vec![],
            );
            assert_eq!(
                result,
                Err(BatchImportError::Join(EnterpriseError::InvalidGeneration))
            );
        }
    }

    #[test]
    fn rejects_invalid_utf8_and_deleted_live_records() {
        let error = join_enterprise_ndjson(
            Cursor::new(vec![0xff, b'\n']),
            Cursor::new(Vec::<u8>::new()),
            "20261010",
            vec![],
        )
        .unwrap_err();
        assert_eq!(
            error,
            BatchImportError::InvalidUtf8 {
                kind: InputKind::Structured,
                line: 1,
            }
        );
        let page = PageKey {
            project: "enwiki".into(),
            page_id: 1,
        };
        let error = join_enterprise_ndjson(
            Cursor::new(structured(1, 17)),
            Cursor::new(regular(1, 17)),
            "20261010",
            vec![page.clone()],
        )
        .unwrap_err();
        assert_eq!(
            error,
            BatchImportError::Join(EnterpriseError::DeletedPageConflict(page))
        );
    }

    fn marker(project: &str, page_id: u64, generation: &str) -> DeletionMarker {
        DeletionMarker {
            page: PageKey {
                project: project.into(),
                page_id,
            },
            generation_id: generation.into(),
        }
    }

    #[test]
    fn scoped_import_rejects_ambiguous_projects_before_parsing() {
        // Even an otherwise empty generation cannot claim a project that the
        // official source-manifest and public-dump validators would reject.
        for project in ["", "_enwiki", "enwiki_", "123wiki", "___", "Enwiki"] {
            assert_eq!(
                join_enterprise_ndjson_scoped(
                    Cursor::new(vec![0xff]),
                    Cursor::new(vec![0xff]),
                    project,
                    "20261010",
                    vec![],
                ),
                Err(BatchImportError::Join(EnterpriseError::InvalidIdentity)),
                "{project}"
            );
        }
        // Legitimate underscore-delimited Wikimedia project IDs still work.
        assert!(join_enterprise_ndjson_scoped(
            Cursor::new(Vec::<u8>::new()),
            Cursor::new(Vec::<u8>::new()),
            "zh_min_nanwiki",
            "20261010",
            vec![],
        )
        .unwrap()
        .is_empty());
    }

    #[test]
    fn scoped_enterprise_import_requires_matching_generation_and_project() {
        let correct = marker("enwiki", 2, "20261010");
        let joined = join_enterprise_ndjson_scoped(
            Cursor::new(structured(1, 17)),
            Cursor::new(regular(1, 17)),
            "enwiki",
            "20261010",
            vec![correct.clone()],
        )
        .unwrap();
        assert_eq!(joined.len(), 1);
        assert_eq!(joined[0].structured.page.page_id, 1);

        assert_eq!(
            join_enterprise_ndjson_scoped(
                Cursor::new(structured(1, 17)),
                Cursor::new(regular(1, 17)),
                "enwiki",
                "20261010",
                vec![marker("enwiki", 2, "20261009")],
            ),
            Err(BatchImportError::Join(EnterpriseError::GenerationMismatch))
        );
        assert_eq!(
            join_enterprise_ndjson_scoped(
                Cursor::new(structured(1, 17)),
                Cursor::new(regular(1, 17)),
                "enwiki",
                "20261010",
                vec![marker("frwiki", 2, "20261010")],
            ),
            Err(BatchImportError::Join(EnterpriseError::InvalidIdentity))
        );
        assert_eq!(
            join_enterprise_ndjson_scoped(
                Cursor::new(structured(1, 17)),
                Cursor::new(regular(1, 17)),
                "frwiki",
                "20261010",
                vec![],
            ),
            Err(BatchImportError::Join(EnterpriseError::IdentityMismatch))
        );
        assert_eq!(
            join_enterprise_ndjson_scoped(
                Cursor::new(structured(1, 17)),
                Cursor::new(regular(1, 17)),
                "enwiki",
                "20261010",
                vec![correct.clone(), correct],
            ),
            Err(BatchImportError::Join(EnterpriseError::DuplicateTombstone(
                marker("enwiki", 2, "20261010").page
            )))
        );
    }

    #[test]
    fn scoped_import_rejects_live_deleted_and_invalid_tombstone_only_batches() {
        let live = marker("enwiki", 1, "20261010");
        assert_eq!(
            join_enterprise_ndjson_scoped(
                Cursor::new(structured(1, 17)),
                Cursor::new(regular(1, 17)),
                "enwiki",
                "20261010",
                vec![live.clone()],
            ),
            Err(BatchImportError::Join(
                EnterpriseError::DeletedPageConflict(live.page)
            ))
        );
        assert!(join_enterprise_ndjson_scoped(
            Cursor::new(Vec::<u8>::new()),
            Cursor::new(Vec::<u8>::new()),
            "enwiki",
            "20261010",
            vec![marker("enwiki", 1, "20261010")],
        )
        .unwrap()
        .is_empty());
        assert_eq!(
            join_enterprise_ndjson_scoped(
                Cursor::new(Vec::<u8>::new()),
                Cursor::new(Vec::<u8>::new()),
                "enwiki",
                "20261010",
                vec![marker("enwiki", 1, "20261009")],
            ),
            Err(BatchImportError::Join(EnterpriseError::GenerationMismatch))
        );
        assert_eq!(
            join_enterprise_ndjson_scoped(
                Cursor::new(Vec::<u8>::new()),
                Cursor::new(Vec::<u8>::new()),
                "enwiki",
                "../unsafe",
                vec![],
            ),
            Err(BatchImportError::Join(EnterpriseError::InvalidGeneration))
        );
    }

    #[test]
    fn snapshot_import_rejects_omitted_categories_and_redirects() {
        let source = structured(1, 17);
        let regular = regular(1, 17);
        let missing_categories = regular.replace(r#","categories":[{"name":"Science"}]"#, "");
        assert_ne!(regular, missing_categories);
        assert_eq!(
            join_enterprise_ndjson(
                Cursor::new(source.clone()),
                Cursor::new(missing_categories),
                "20261010",
                vec![],
            ),
            Err(BatchImportError::Parse {
                kind: InputKind::Regular,
                line: 1,
                error: EnterpriseError::MissingField("categories"),
            })
        );
        let missing_redirects = regular.replace(r#","redirects":[]"#, "");
        assert_ne!(regular, missing_redirects);
        assert_eq!(
            join_enterprise_ndjson(
                Cursor::new(source),
                Cursor::new(missing_redirects),
                "20261010",
                vec![],
            ),
            Err(BatchImportError::Parse {
                kind: InputKind::Regular,
                line: 1,
                error: EnterpriseError::MissingField("redirects"),
            })
        );
        assert!(join_enterprise_ndjson(
            Cursor::new(structured(1, 17)),
            Cursor::new(regular),
            "20261010",
            vec![],
        )
        .is_ok());
    }
}
