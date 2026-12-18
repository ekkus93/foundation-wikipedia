# Owner decisions 7-10: source rules (2026-12-18)

Implements decisions 7-10 of [OWNER_DECISIONS_2026-12-18.md](OWNER_DECISIONS_2026-12-18.md)
(REM-011.2 questions 1-3, REM-013.2 open question 1). Unit tests only; no network, dataset, LLM or
new fixtures. Each test was written first and run against the unmodified code; the failure output
is quoted. This is offline evidence, not exact-head CI qualification.

## 7. Two page IDs with one namespace and title: error

- **Code:** `crates/wiki-pack-builder/src/public_dump_pack.rs`, `index_dump_pages`. The index
  already holds every namespace-0 page of a dump member, keyed by `title_key` (underscore and
  first-letter normalization). A second page under an existing key now returns an error, reported
  as `DumpPackError::Dump("pages A and B share the title ...")`. Before, `HashMap::insert` silently
  replaced the first page.
- **Test:** `public_dump_pack::tests::two_page_ids_with_one_title_in_a_member_fail_the_read`
  (same title; `right_angle` vs `Right angle`; same title in namespace 1 is accepted; distinct
  titles accepted).
- **Baseline:**
  ```
  thread '...two_page_ids_with_one_title_in_a_member_fail_the_read' panicked at crates/wiki-pack-builder/src/public_dump_pack.rs:2917:9:
  assertion failed: matches!(read(both), Err(DumpPackError::Dump(_)))
  test result: FAILED. 0 passed; 1 failed
  ```
- **Bound / limitation:** the check needs no extra memory (it reuses the index, already capped at
  `MAX_INDEXED_PAGES`), and every pack build goes through this index. It covers one dump *member*
  (one page-range file), not the whole dump: two members cannot be compared without an external
  sort, and MediaWiki's page ranges do not overlap. Only namespace 0 is indexed, so other
  namespaces are not checked. The diagnostic JSONL reader (`DiagnosticRevisionLines`) and the XML
  collector stream with O(1) state and have no title set; adding one there would be unbounded at
  enwiki scale (up to 100,000,000 records), so duplicates there are not rejected.

## 8. Live Enterprise NDJSON: LF-only

- **Code:** `crates/wiki-source/src/enterprise_ndjson.rs`, `parse_lines`. The code that stripped a
  CR before the LF is gone; any CR in a record now returns the new
  `BatchImportError::InvalidLineEnding { kind, line }`. This covers CRLF, a CR used as JSON
  whitespace inside the record, and a CR on an unterminated last line. The oversize check still
  runs first. `parse_lines` also reads the deletion/tombstone batches, which are now LF-only too.
- **Tests:** new `enterprise_ndjson::tests::rejects_cr_anywhere_in_a_record_like_every_other_input`.
  The old `joins_out_of_order_crlf_and_no_final_newline` encoded the old behaviour; it is renamed
  `joins_out_of_order_lf_and_no_final_newline` and uses LF.
- **Baseline** (the new variant added, `parse_lines` unchanged):
  ```
  thread '...rejects_cr_anywhere_in_a_record_like_every_other_input' panicked at crates/wiki-source/src/enterprise_ndjson.rs:331:38:
  called `Result::unwrap_err()` on an `Ok` value: [JoinedEnterpriseArticle { ... page_id: 1 ... }]
  test result: FAILED. 13 passed; 1 failed
  ```
- **Limitation:** `BatchImportError` gained a variant; nothing outside `enterprise_ndjson.rs`
  matches it exhaustively (searched the workspace).

## 9. Redirect to its own title: malformed

- **Code:** `crates/wiki-source/src/public_dump_page_meta.rs`: new `is_self_redirect(title,
  target)` (compares `wiki_model::wikipedia_title_key`, the shared identity: underscores are
  spaces, first letter folded, nothing else), checked in `PageMetadataCollector::push` at
  `BeginRevision` (`PageMetadataError::InvalidField`; applies to the XML path and so to pack
  builds). `crates/wiki-source/src/public_dump_revision_jsonl.rs`, `DiagnosticRevisionLines::validate`,
  rejects it as `RevisionRecordError::InvalidRecord`.
- **Tests:** `public_dump_page_meta::tests::a_redirect_to_its_own_title_is_rejected_as_malformed`
  and `public_dump_revision_jsonl::tests::a_redirect_to_its_own_title_is_rejected_as_malformed`
  (`Physics`->`Physics`, `Physics history`->`Physics_history`, `physics`->`Physics`, a namespace
  prefix; a redirect to `PHYSICS` or another title stays valid).
- **Baseline:**
  ```
  thread 'public_dump_page_meta::tests::a_redirect_to_its_own_title_is_rejected_as_malformed' panicked at crates/wiki-source/src/public_dump_page_meta.rs:534:13:
  assertion `left == right` failed: Physics -> Physics
    left: Ok(Some(PublicDumpPage { ... redirect_target: Some("Physics") }))
   right: Err(InvalidField)
  thread 'public_dump_revision_jsonl::tests::a_redirect_to_its_own_title_is_rejected_as_malformed' panicked ...
  test result: FAILED. 0 passed; 2 failed
  ```
- **Limitation:** a redirect target with a `#fragment` is not stripped, so `A` -> `A#Section` is
  not treated as a self-redirect (not specified; say if it should be). An unusable-title redirect
  that the pack-reader collector skips is skipped before this check.

## 10. Title or namespace mismatch under the same page and revision IDs: fail

- **What `RevisionMismatch` compared** (`crates/wiki-source/src/online_article.rs`,
  `check_rendered_revision`): page ID, revision ID, title, and namespace, all as one error.
- **Code:** a new `OnlineArticleError::IdentityMismatch` is returned when the page and revision
  IDs match but the title does not fit (different, empty, forbidden or absent) or the namespace
  differs. `RevisionMismatch` now means only a different page ID or revision ID (a true
  re-creation). `crates/wiki-pack-builder/src/public_dump_pack.rs`: new
  `DumpPackError::IdentityMismatch(title)`, mapped in `render_dump_article`. `pack_build.rs` is
  unchanged: it has leave-out arms only for `RevisionChanged` and `EmptyRender`, so the new error
  falls through to `rendered => rendered?` and fails the build, even in a job. The online reader
  (not the dump path) also returns `IdentityMismatch` for these cases.
- **Tests:** `a_job_leaves_out_recreated_and_empty_articles_but_stops_on_other_failures` (extended:
  a page whose render has the dumped IDs but `ns:1` fails with `IdentityMismatch` with
  `leave_out` true and false; the re-created and empty cases are unchanged), and, updated for the
  split in `wiki-source`: `online_article::tests::a_dump_revision_may_be_rendered_under_a_newer_title_and_nothing_else`,
  `rendered_namespace_cannot_disagree_with_pinned_revision`, `rejects_mismatched_identity_and_stale_html`
  and `online_fetch::tests::rendered_namespace_mismatch_preserves_local_fallback`. These four
  encoded the old merged error; their title/namespace cases now expect `IdentityMismatch`, and
  their page-ID/revision-ID cases still expect `RevisionMismatch`.
- **Baseline** (new variant added, not yet returned):
  ```
  online_article::tests::a_dump_revision_may_be_rendered_under_a_newer_title_and_nothing_else
    left: Err(RevisionMismatch)  right: Err(IdentityMismatch)
  online_article::tests::rendered_namespace_cannot_disagree_with_pinned_revision  (ns 1)
    left: Err(RevisionMismatch)  right: Err(IdentityMismatch)
  online_fetch::tests::rendered_namespace_mismatch_preserves_local_fallback
    left: Flow(Article(RevisionMismatch))  right: Flow(Article(IdentityMismatch))
  test result: FAILED. 93 passed; 3 failed
  ```
  and, in wiki-pack-builder before mapping:
  ```
  assertion failed: matches!(build(&definition(&["Hypotenuse", "Moved page"]), "identity", leave_out),
      Err(DumpPackError::IdentityMismatch(title)) if title == "Moved page")
  ```
  (With the code before this change the same page would have been `RevisionChanged` and left out.)
- **Limitation / question:** a *valid* newer title under the same IDs (a rename since the dump) is
  still accepted and packed under the dump title with a report line. That is a separate, earlier
  behaviour (`a_page_renamed_after_the_dump_is_packed_under_its_dump_title`), and I read decision
  10 as not overriding it. If a rename should also fail, `renamed_ok` in
  `check_rendered_revision` is the switch.

## CI (exact head `c3654b47`)

All six workflows passed on `c3654b47`, which contains this work:
- Rust workspace `50288582772`;
- Pack inputs on Windows and macOS `50288582830`;
- Platform shells `50288582690`;
- Android Rust ABI qualification `50288582750`;
- Android record codec probe `50288582876`;
- Android FFI bridge `50288582793`, attempt 2.

The bridge's first attempt failed two `PackImagesUiTest` cases ("the red PNG figure not drawn", 30 s timeout, with the screen mostly flat `#606060`). Since the previous green head, nothing on the Android side changed apart from seven search lines in `android.rs`. The re-run of the same commit passed all 84 tests.
