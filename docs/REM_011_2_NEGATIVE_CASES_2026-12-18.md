# REM-011.2 negative-case coverage (2026-12-18)

Scope: duplicate/deleted/recreated/redirect/title/category-cycle/schema-drift negative cases,
timestamp/calendar/project checks, LF-only diagnostic boundaries. Unit tests only: no network,
dataset, LLM or new fixtures. This is offline fixture evidence, not independent authentication of
Wikimedia publication. Category traversal lives in `wiki-pack-builder`, not `wiki-source`.

## Coverage table

Paths are under `crates/`. "NEW" marks tests added by this change.

| Class | Existing coverage | Gap found |
|---|---|---|
| Duplicate page IDs | `wiki-source/src/public_dump_ingest.rs` `rejects_out_of_range_and_duplicate_ids_without_recovery`; `public_dump_page_meta.rs` `rejects_partial_page_and_duplicate_outer_id_permanently`; `public_dump_census_stream.rs` `fails_closed_on_duplicate_invalid_and_unsorted_ids`, `duplicate_after_valid_first_shard_cannot_be_laundered_by_ending_second`; `public_dump_revision_jsonl.rs` `classifies_out_of_order_records_and_poisoned_iteration`; deletion decoder `decoder_rejects_duplicate_page_ids_before_join`, `rejects_duplicate_deleted_pages_and_conflict_with_live_article`; `enterprise.rs`/`join.rs`/`enterprise_ndjson.rs` duplicate-page tests | none |
| Deleted pages | `enterprise_pinned_deletions.rs` (conflict with live article, stale/foreign pin); `join.rs` `deleted_page_markers_cannot_coexist_with_live_components`, `rejects_foreign_project_tombstones`, `generation_scoped_tombstones_reject_stale_and_foreign_deletions`; `enterprise_ndjson.rs` scoped tombstone tests | deletion decoder: wrong project/generation in a record, page ID > i64::MAX, negative/string page ID, escaped duplicate key, missing field, non-object lines, blank lines had no direct decoder test (NEW) |
| Recreated pages (same ID, new revision) | `join.rs` stale-tombstone test; `enterprise_ndjson.rs` `refuses_revision_mismatch_and_duplicate_page` | diagnostic JSONL: same page ID reappearing with a different revision ID, ID gap for a deleted page, spliced record from another generation (NEW `a_recreated_page_id_with_a_new_revision_is_a_duplicate_not_an_update`) |
| Redirects | `public_dump_xml_events.rs` `redirect_attributes_must_match_strict_diagnostic_contract`, `redirect_attribute_whitespace_...`; JSONL `rejects_xml_forbidden_page_titles_and_redirect_targets`; `local_title_index.rs` unverified/ambiguous redirect tests; `online_title.rs` `rejects_cycles_wrong_alias_and_missing_pages`; pack-builder `selection.rs` `pinned_receipts_reject_unselected_redirect_cycles_and_overlong_chains` | JSONL empty/wrong-typed `redirect_target` (NEW, in the schema-drift test) |
| Title identity/collision | `public_dump_page_meta.rs` zero-width/noncharacter/directional tests; JSONL `diagnostic_titles_and_redirects_match_xml_unicode_identity_policy`; `local_title_index.rs` alias de-duplication | **Two different page IDs with the same title in one namespace are not rejected by any layer** (see questions). Empty/null/non-string JSONL title (NEW) |
| Category cycles / fan-out | pack-builder `dump_categories.rs` `a_topic_resolves_through_subcategories_redirects_and_cycles` (2-cycle); `selection.rs` `repeated_category_edges_use_unique_queue_budget`, `warns_on_unusually_broad_category_fanout_...`, `large_topic_preview_bounds_warnings_...` | self-loop and 3-cycle (with a self-loop on the third) from every entry point at the depth cap, duplicate article IDs (NEW `self_loops_and_longer_category_cycles_terminate_with_each_page_once`) |
| Schema drift | JSONL `fails_closed_on_corrupt_revision_content_and_duplicate_fields` (partial), `deny_unknown_fields`; deletion `refuses_noncanonical_or_truncated_deletion_records`; `strict_json.rs` nested-duplicate tests | JSONL: each field missing in turn, wrong JSON types, null for non-optional, schema_version 0/"1"/1.5, page/revision ID 0 and > i64::MAX, uppercase/over-long digest, non-object top level, two values on one line (NEW `schema_drift_in_fields_types_and_digest_encoding_fails_closed`); escaped-spelling duplicate keys for several fields (NEW `duplicate_keys_are_rejected_for_every_field_including_escaped_spellings`) |
| Timestamps / calendar | `public_dump_page_meta.rs` `rejects_noncanonical_or_impossible_revision_timestamps`; `online_article.rs` `revision_timestamp_rejects_impossible_calendar_dates`; `public_dump.rs` `accepts_daily_public_dump_dates_and_rejects_impossible_calendar_days`; `public_dump_census_stream.rs` noncalendar generation; JSONL `diagnostic_generation_date_matches_...`, `rejects_revisions_dated_after_the_pinned_publication_day` | JSONL timestamp forms: lowercase t/z, space separator, no Z, fractional seconds, offset, leap second `:60`, month 0/13, day 0, year 0000/non-leap Feb 29 (1900, 2025), empty; leap-day revision accepted; whole publication day inclusive; leap-day generation (NEW `timestamps_use_the_canonical_calendar_form_and_the_publication_day_bound`) |
| Project / siteinfo identity | `public_dump_xml_events.rs` `checks_optional_siteinfo_database_against_pinned_project`; `public_dump_ingest.rs` `pinned_native_ingest_rejects_forged_siteinfo_database_identity`; `public_dump_bzip2.rs`, `public_dump_census_ingest.rs` siteinfo tests; `lib.rs` `generation_project_identity_matches_official_dump_syntax`; JSONL scope tests; `join.rs`/`enterprise.rs` cross-project tests | none |
| LF-only diagnostics | JSONL: CRLF everywhere, missing final LF (`fails_closed_on_...`); census `rejects_malformed_truncated_or_unbounded_lines` (`1\r\n`); deletion CRLF | JSONL: CR as JSON whitespace between tokens, CR-only separator, CR inside a string; escaped `\r` in wikitext preserved; blank / whitespace-only lines (NEW two tests). **Deletion decoder: a bare CR mid-record was accepted (BUG, fixed)** |

## Tests added

- `public_dump_revision_jsonl.rs`: `bare_cr_anywhere_in_a_record_is_rejected_but_escaped_cr_text_is_kept`, `blank_and_whitespace_only_lines_are_not_skipped`, `schema_drift_in_fields_types_and_digest_encoding_fails_closed`, `duplicate_keys_are_rejected_for_every_field_including_escaped_spellings`, `timestamps_use_the_canonical_calendar_form_and_the_publication_day_bound`, `a_recreated_page_id_with_a_new_revision_is_a_duplicate_not_an_update`. All passed against unmodified code.
- `enterprise_pinned_deletions.rs`: `deletion_feed_rejects_bare_cr_blank_lines_and_scope_or_schema_drift`, `deletion_feed_accepts_the_largest_page_id_in_any_order_but_never_a_duplicate`.
- `wiki-pack-builder/src/selection.rs`: `self_loops_and_longer_category_cycles_terminate_with_each_page_once`.

## Bug found and fixed

`decode_pinned_deletions` only rejected a CR immediately before the final LF. Its documentation says
the feed is canonical LF-only, but a CR elsewhere in the line is JSON whitespace to `serde_json`, so
`{\r"schema_version":1,...}\n` decoded successfully and the pin covered those bytes.

Baseline failure before the fix:

```
thread 'enterprise_pinned_deletions::tests::deletion_feed_rejects_bare_cr_blank_lines_and_scope_or_schema_drift' panicked
accepted deletion record: "{\r\"schema_version\":1,\"project\":\"enwiki\",\"generation_id\":\"20261010\",\"page_id\":2}\n"
test result: FAILED. 9 passed; 1 failed
```

Fix: any CR in a line now returns `InvalidTerminator` (`line.contains(&b'\r')`). Existing CRLF test still passes.

## Remaining gaps / questions

1. **Title collisions**: nothing rejects two different page IDs with the same namespace+title (XML ingest, JSONL, census). MediaWiki guarantees uniqueness in a consistent dump, so a duplicate title signals a corrupt or spliced source, but rejecting it needs a per-namespace title set (memory-bounded at enwiki scale, so likely a sorted/external check). No test was added because the intended behaviour (reject vs. warn, and where) is a design decision.
2. **Enterprise NDJSON live records** (`enterprise_ndjson.rs`) deliberately accept CRLF (`joins_out_of_order_crlf_and_no_final_newline`) and treat a bare CR as JSON whitespace. That is a different, non-diagnostic contract; left as is. Confirm whether Enterprise inputs should be LF-only too.
3. A redirect target equal to its own title (self-redirect) is accepted by the JSONL reader; not tested because the spec does not say whether a dump may contain one.
4. Category fan-out limits in the pinned graph are warnings, not rejections; covered by existing tests, no change.

## CI

Merged to master and qualified on exact head `4579c996241399a85f3954739916bacad7b3b0a9` (it also contains REM-009.1), all passed:

| Workflow | Run |
| --- | --- |
| Rust workspace | 50272823201 |
| Platform shells | 50272823199 |
| Android FFI bridge | 50272823316 |
| Android Rust ABI qualification | 50272823090 |
| Android record codec probe | 50272823146 |
| Android install smoke | 50272823117 |
| Pack inputs on Windows and macOS | 50272823278 |

## CI (exact head `c3654b47`)

All six workflows passed on `c3654b47`, which contains this work:
- Rust workspace `50288582772`;
- Pack inputs on Windows and macOS `50288582830`;
- Platform shells `50288582690`;
- Android Rust ABI qualification `50288582750`;
- Android record codec probe `50288582876`;
- Android FFI bridge `50288582793`, attempt 2.

The bridge's first attempt failed two `PackImagesUiTest` cases ("the red PNG figure not drawn", 30 s timeout, with the screen mostly flat `#606060`). Since the previous green head, nothing on the Android side changed apart from seven search lines in `android.rs`. The re-run of the same commit passed all 84 tests.
