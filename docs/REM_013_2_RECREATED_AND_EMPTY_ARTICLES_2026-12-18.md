# REM-013.2 — recreated-page and empty-render articles (2026-12-18)

Scope: a series job leaves out an individually re-created or empty-render article with a named
notice; systemic failures still fail the build. REM-013.2 stays unchecked in the remediation
TODO (qualification needs exact-head CI evidence).

## Recorded rule

`docs/WIKIPEDIA_AI_READER_TODO.md:978` (ARCH-001 list): "**One bad article fails a whole pack
build.** `enwiki-biology-147`/`148` failed twice on a page re-created since the dump (revision
mismatch) and on a Wikidata soft-redirect stub (empty render). Leave such articles out with a
notice, as deleted articles already are."

`WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md:170` (R-013): leaving out an individually
unavailable/recreated/unrenderable article with a durable named notice is allowed "when permitted
by the accepted policy"; a systemic source/authentication/integrity failure MUST still fail.

## Coverage

| Case | Before | After |
| --- | --- | --- |
| Deleted since dump (`nosuchrevid`) | omitted with notice in jobs; `a_job_leaves_out_and_lists_articles_missing_from_the_dump_or_deleted_since` | unchanged |
| Text hidden since dump | same test | unchanged |
| Re-created / revision mismatch | `Render{reason:"…RevisionMismatch"}`; failed the job. Asserted only as a strict failure (`a_page_renamed_after_the_dump_is_packed_under_its_dump_title`, `mismatched_dumps_missing_titles_and_other_revisions_are_refused`) | new `RevisionChanged`; omitted in jobs; notice `<title>: article left out: re-created on the wiki since the dump`; strict builds still fail |
| Empty render | `Render{reason:"Empty"}`; failed the job; no test | new `EmptyRender`; omitted in jobs; notice `<title>: article left out: it renders with no readable text`; strict builds still fail |
| Unfetchable render (transport error) | fails | still fails (tested) |

New test: `public_dump_pack::tests::a_job_leaves_out_recreated_and_empty_articles_but_stops_on_other_failures`.

## Baseline failure

Test written first (with the two new error variants present but unused):

```
called `Result::unwrap()` on an `Err` value: Render { title: "Recreated page",
reason: "rendered revision rejected: RevisionMismatch" }
```

The empty-render case was masked by that first failure in the baseline run; it is covered by the
same test after the fix.

## Changes

- `DumpPackError::{RevisionChanged, EmptyRender}`, mapped in `render_dump_article` from
  `OnlineArticleError::RevisionMismatch` and `RenderedArticleError::Empty`.
- `pack_build.rs`: with `leave_out_unavailable` (jobs), both are omitted and reported in
  `report.notices`. All omission kinds share the `MAX_LEFT_OUT_ARTICLES` cap (previously the cap
  excluded nothing new), so many failures still fail the job.
- Two existing strict-build tests now expect `RevisionChanged` instead of `Render{…}`.
- Dump member digest, project/identity, transport errors and other render rejections are untouched
  and still fail.

## Open questions

1. `RevisionMismatch` also covers a title or namespace mismatch for the same page/revision IDs.
   It is now omitted too (per-article, but arguably an identity signal). Say if namespace/title
   mismatch should instead fail.
2. Whether the real Wikidata soft-redirect stub renders to `RenderedArticleError::Empty` is
   unverified here (inline test data only); an empty `text` field is `InvalidResponse` and still
   fails.
3. Omissions appear in the build report notices; whether job receipts need a separate durable
   record is for REM-013.4 to compare.

## CI (exact head `c3654b47`)

All six workflows passed on `c3654b47`, which contains this work:
- Rust workspace `50288582772`;
- Pack inputs on Windows and macOS `50288582830`;
- Platform shells `50288582690`;
- Android Rust ABI qualification `50288582750`;
- Android record codec probe `50288582876`;
- Android FFI bridge `50288582793`, attempt 2.

The bridge's first attempt failed two `PackImagesUiTest` cases ("the red PNG figure not drawn", 30 s timeout, with the screen mostly flat `#606060`). Since the previous green head, nothing on the Android side changed apart from seven search lines in `android.rs`. The re-run of the same commit passed all 84 tests.
