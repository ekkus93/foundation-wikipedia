# REM-022: the totals search ranks with, after removals and updates

For [R-022](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-022). Found by [REM-021.6 on the host](REM_021_6_FULL_LIBRARY_HOST_MEASUREMENTS_2026-12-24.md) (its defect 3). Fixed on the host; nothing was run on the phone, and no checklist box is ticked.

## Cause

`article_fts` is contentless with `contentless_delete=1`. FTS5 keeps the number of entries and the total tokens of each column in an "averages" record (`%_data` row 1), and `bm25()` ranks with them: the number of entries (`xRowCount`) in each word's inverse document frequency, and total tokens over entries (`xColumnTotalSize`) as the average length. A word's document frequency is counted from the index, live entries only.

In the bundled SQLite 3.46.0 (`libsqlite3-sys` 0.30.1, `sqlite3.c`):

| Function | What it does with the totals |
|---|---|
| `sqlite3Fts5StorageDelete` | loads them, then takes `fts5StorageContentlessDelete` for this table, which adds a tombstone and never touches them; only `fts5StorageDeleteFromIndex` (other table kinds, which tokenise the old text) subtracts |
| `sqlite3Fts5StorageIndexInsert` | adds every insert |
| `fts5StorageLoadTotals`, `sqlite3Fts5StorageSync` | cached only inside a transaction; written at commit, savepoint or `flush`, then forgotten |
| `%_docsize` | the row of a deleted entry is deleted, so it holds exactly the live entries |
| `optimize`, `merge` | rewrite segments, dropping tombstones; the totals are not touched |
| `rebuild` | refused for a contentless table |
| `delete-all` | resets them, with the whole index |
| `integrity-check` | checks them only when it can re-read the content, so never here |

Reproduced with that SQLite built from the registry source:

```sql
CREATE VIRTUAL TABLE t USING fts5(title, body, content='', contentless_delete=1);
INSERT INTO t(rowid,title,body) VALUES (1,'cell','a b c'),(2,'atom','d e'),(3,'star','f g h i');
SELECT hex(block) FROM t_data WHERE id=1;          -- 030309: 3 entries, 3 and 9 tokens
SELECT bm25(t) FROM t WHERE t MATCH 'cell';        -- -0.5108
DELETE FROM t WHERE rowid=2; INSERT INTO t(rowid,title,body) VALUES (2,'atom','d e');  -- three times
SELECT hex(block) FROM t_data WHERE id=1;          -- 06060F: 6 entries, 6 and 15 tokens
INSERT INTO t(t) VALUES('optimize'); INSERT INTO t(t,rank) VALUES('merge',-16);
INSERT INTO t(t) VALUES('integrity-check');        -- passes
SELECT count(*) FROM t_docsize;                    -- 3
SELECT bm25(t) FROM t WHERE t MATCH 'cell';        -- -1.2275
```

**Later SQLite.** 3.54.0 (2026-10-09) subtracts the deleted entry's lengths in `fts5StorageContentlessDelete`; 3.53.3 and earlier do not (read from each release's `fts5_storage.c`). The same script on 3.54.1 keeps `030309` and `-0.5108`. The [3.54.0 release log](https://sqlite.org/releaselog/3_54_0.html) does not mention it, and no forum report was found.

**What is not affected.** Title matches are ordered from each entry's own `%_docsize` lengths, not from the totals. The counts that leave very common words out read live entries.

## Options

| Option | Verdict |
|---|---|
| **a. Keep the record right ourselves** | **Chosen.** No format, schema or toolchain change; costs nothing measurable; repairs existing libraries |
| Bump SQLite to 3.54 or later | Not taken. The crate that bundles it (`rusqlite` 0.41.1, `libsqlite3-sys` 0.39.1) declares Rust 1.89, and the workspace pins 1.85.1. It also repairs nothing: a library already wrong stays wrong |
| b. Rank with the app's own statistics | A replacement for `bm25` needs an FTS5 auxiliary function, registered through SQLite's C API. `rusqlite` 0.32 does not wrap it, and the workspace forbids `unsafe` |
| c. One index per pack | Query fan-out over every pack, the same own ranking as b to compare scores across indexes, a schema change and a migration. Rejected by ADR 0012 and 0013; a correct record makes it unnecessary |
| d. Delete with the old text (`contentless_delete=0`, or external content) | FTS5 would keep the totals, and write no tombstones. But every removal would re-read and tokenise every removed article from its pack (the text must match what was indexed to the token, or the index is corrupted), a missing or damaged pack could not be removed, delete markers cost about as much index writing as inserts (estimated, not measured), and every library would need a rebuild to change the table. An external-content table would instead keep a second copy of the text |

Tombstones themselves are left as they were: FTS5 drops them when it merges a segment, at the latest once 40% of it is deleted (`deletemerge`, REM-021.3). They cost space and reading until then, and do not change an answer.

## Design

`crates/wiki-store/src/library/ranking_totals.rs`.

**At every delete.** The four places that delete search entries (removal, publishing an update, discarding a staged install, settling which copy is searched) call `delete_entries`, inside the transaction that stops referring to them:

1. FTS5's `flush`, so the record on the page is current and FTS5 holds nothing it could write over it;
2. read the record;
3. for each entry, read its lengths from `%_docsize` and delete it;
4. `flush`, then write the record as it was before the deletes, less those lengths.

The record is written as an absolute value, so a later SQLite that subtracts by itself does not have the lengths taken off twice. It is one `UPDATE` of a row FTS5 rewrites anyway, in the same transaction: a crash leaves both or neither.

**Why writing a shadow table is safe here.** The format is the three varints `fts5StorageSaveTotals` writes. After `flush`, FTS5 holds no copy (`bTotalsValid=0`) and reads the row again when it next needs it, from the same or a later connection; its blob handle reopens if the row changed. Nothing else is derived from the record. SQLite's defensive mode, which would refuse the write, is off (the tests write through the same build). A change of this format by a later SQLite would fail the equality tests.

**Repair of existing libraries.** `recount` adds up `%_docsize` and writes the record if it differs. `merge_search_index` runs it before its first step, even if the merge is then stopped. Both apps call that shortly after opening and after changes, so a library already wrong, such as the phone's, is right after its next launch, with no rebuild and no schema change. It reads one small row per article, not the index. It also covers an older build of schema 8 opening the library afterwards and skewing it again.

**No schema, pack format or exported interface changes.** The bindings need no regeneration.

## Tests

- `ingest::an_update_leaves_no_deleted_entries_in_the_ranking_totals`, no longer ignored.
- `tests/totals.rs`: after a removal (with copies falling back to another pack), an official update and a custom replacement, a batch of updates, repeated remove-and-reinstall, an install failing at publish, and with the index in its own file, the averages record and every searched article's lengths equal a fresh library's, and so does every answer, rank to the bit, at limits 20 and 100. A library skewed as an old build leaves it is repaired by a merge, stopped or not, and not written again; a removal before the repair takes only its own entries off. All nine fail with the two writes taken out.
- `ingest::search_results_do_not_depend_on_how_the_index_was_written` now requires a rebuild after an update to give identical ranks; before, only identical order.

## Kill sweep

`tests/sweep.rs` now requires, after every kill, the record to equal the sum of `%_docsize`, and compares ranked results with ranks between states. A `recount` operation starts from a skewed record and kills around the repair.

Long mode, seed 24301, release build, Linux (ext4), loaded host, for the operations whose code this touches: install, adopting install, update, replacement, batch, removal, merge, recount and restore, each with the index in the library database and in its own file. **Every run passed**, built from the fix as committed.

- Step kills: all steps of each operation, except writes, which are sampled (70 of the batch's 2,221 steps).
- Timed kills: 200 per operation and layout, 3,600 in all.
- Log cuts: 4,634 states a disk could hold and 5,770 further back.
- Repairs asked for: none with one file; with the index in its own file, after some kills of install, adopt, update, replace, batch and remove, which is that layout's design (REM-009.5, observation 2).

Not run again: rebuild, repair, volume and migrate (their code is unchanged), and the real-pack kill test.

This closes the first observation of [REM-009.5](REM_009_5_CRASH_RECOVERY_NEW_WRITE_PATH_2026-12-24.md) (a killed install ranked slightly differently until a rebuild): the discarded entries are taken off in the transaction that discards them.

## Real packs

The 49 version 3 article packs (233,145 articles), host, `library_ops`; `dump` now also writes the averages record and every searched article's lengths. Its 69 queries at limits 20 and 100 give 138 result lists. Each row is compared with the same freshly installed library.

| Library | Result lists that differ | Ranking inputs and every other row |
|---|---|---|
| 16 packs (cs-01, earthspace-14, all of biology) removed and reinstalled by the **old** build | 48 (16 at limit 20, 3 in the top five, no first hit) | totals wrong, everything else equal |
| The same library after **one merge call of the fixed build** (the repair) | 0, byte for byte | equal |
| 16 packs removed and reinstalled by the fixed build | 0, byte for byte | equal |
| Then six packs (cs-01, cs-02, maths-04, maths-05, physics-01, physics-02) removed, installed at version 2 and **updated** to version 3 by the fixed build | 0, byte for byte | equal |

The old build's 48 is the figure REM-021.6 measured.

## Costs

Same library, the old build and the fixed one, in turn:

| | Old | Fixed |
|---|---|---|
| Remove cs-01, written bytes | 22,890,720 | 22,890,720 |
| Remove earthspace-14 (largest), written bytes | 71,114,240 | 71,114,240 |
| Install cs-01 again, written bytes | 172,130,165 | 172,130,165 |
| Bytes read by those removals | 23.5 and 63.4 MB | the same to a byte |

Not a byte more is written: the record is on a page FTS5 rewrites in the same transaction. Times (0.4 to 3.9 s) moved with the host's load (20 to 40) far more than with the build, so no time difference is claimed.

The repair of the skewed library was one call: 0.18 s, 3.5 MB read, 8 KB written. Every later merge call reads about the same (the `%_docsize` table) and writes nothing for it.

A **removal** reads one `%_docsize` row per entry it deletes, which FTS5 reads anyway. Nothing on a write path grows with the library; only the merge call's recount does.

## Unproven

- The phone: nothing was run there. The repair's read of `%_docsize` on a cold card behind FUSE is not timed.
- exFAT, and power loss. The write shares its transaction with the deletes, so the claim is SQLite's atomic commit.
- Real packs, **custom replacement** and an update with **image volumes**: not run (synthetic tests cover replacement; volumes have no search entries).
- Desktop and Android were not built or run; neither calls anything new.
