# REM-021.6: bounded index merging during a batch of installs

Fixes defects 1 and 2 of the [full-library host measurements](REM_021_6_FULL_LIBRARY_HOST_MEASUREMENTS_2026-12-24.md). Design record: [ADR 0014](adr/0014-bounded-merging-during-a-batch.md). Host only; nothing was run on the phone, and no checklist box is ticked.

## Summary

In a 49-pack batch on the host, no install now pays for a cascade:

- **Longest install** 48 s → 16 s (fresh) and 36 s → 22 s (update); the most one install wrote 2.5 GB → 0.65 GB and 2.6 GB → 0.71 GB.
- **Longest wait for the database** 39 s → 1.0 s and 29 s → 1.2 s.
- **Peak database size** 2.29 GB → 1.23 GB (fresh: no growth beyond the end size) and 3.33 GB → 1.98 GB (update: 0.69 GB above the end size, from 2.05 GB above).
- **Total written** rose: 17.6 → 19.1 GB fresh (+9%), 21.6 → 26.4 GB update (+22%), and syncs by about half. This is the price paid.
- **Search answers and rows are identical** across before and after, fresh and updated.

**Not met:** an update's temporary space is not a small multiple of one pack. It is the old entries waiting to be rewritten (below).

## What FTS5 does

The bundled SQLite is 3.46.0 (`libsqlite3-sys` 0.30.1, `sqlite3/sqlite3.c`). Line numbers are of that file.

- **A new segment on level 0** is written by `fts5FlushOneHash` (246025): at commit, at a savepoint, and whenever the pending terms pass `hashsize` (1 MiB), so one article batch writes several.
- **Every flush ends in** `fts5IndexAutomerge` and then `fts5IndexCrisismerge` (246224–246225). `automerge` is 0 here, so the first does nothing.
- **`fts5IndexCrisismerge`** (245506): while the level holds `nCrisisMerge` (16, `FTS5_DEFAULT_CRISISMERGE`, 235661) segments or more, merge the whole level into the next with no page limit (`fts5IndexMergeLevel(..., 0)`), then look at the next level. That loop is the cascade, and it runs inside whatever statement flushed: an article insert, or a delete.
- **A level's count** is `nSeg` in the structure record (`%_data` row 10, `fts5StructureDecode`, about 241590). Segments can also move between levels (`fts5StructurePromote`, 242012).
- **`merge=N`** (`sqlite3Fts5IndexMerge`, 246357; `fts5IndexMerge`, 245429) picks the level with the most segments, or a merge already under way, if it has `usermerge` of them; failing that a level of which `deletemerge` percent is deleted. It stops at the first new term after `N` output pages (`fts5IndexMergeLevel`, 245233), trims the pages it has consumed from its inputs, and carries on at the next call. So one step is bounded by about `N` pages plus one term's entries, and a merge done in steps needs little more space than it started with.
- **A delete on a `contentless_delete=1` table** adds a tombstone to every segment whose origin range covers it, the output of a half-done merge included (`sqlite3Fts5IndexContentlessDelete`), so deletes between steps are not lost. A test holds this.

The [documentation](https://www.sqlite.org/fts5.html) (§6.1, 6.2, 6.8, 6.14) agrees; it says of `crisismerge` that such an insert "may take a long time to complete".

### What that did to a batch

Level counts traced after every article batch of a 49-pack fresh import: each pack adds about six segments to level 1 (each a crisis merge of 16 level-0 segments, some 1,100 pages). Level 1 therefore fills about every third pack, which made those installs cost twice the others. Level 2 filled at the 49th pack: 16 segments of about 15,000 pages each, merged inside one insert, about 1 GB.

## The schedule

`crates/wiki-store/src/library/search_merge.rs`, `Library::merge_during_install`, called by the install under its writer lock: once before the first article batch and after each batch commits.

- A step is `merge=500` in its own transaction (`synchronous = NORMAL`), with the database released and a 4 ms pause between steps.
- `usermerge` is set to **10** for these steps: a level is merged once it holds 10 segments. The final merge sets it back to 2 in each of its steps.
- **At most 4 steps** a call (about 2,000 pages of output, several times what a batch adds), so a large level is merged over many batches and packs.
- **Past 4** only while a level holds **14** segments or more.
- Nothing is run unless the structure record shows a merge under way, a level of 10, or a level 40% deleted, so a settled library pays one row read.

**The bound.** A level above 0 gains a segment only from a merge of the level below, at most a couple a transaction, and is brought under 14 before the next batch; it cannot reach 16, so there is no cascade. **Level 0 can still reach 16 inside an article batch** (a batch of real articles writes 5 to 13 segments), and FTS5 then merges those 16: a few thousand pages at most, of the order of what the batch itself wrote, and into level 1 only.

`automerge` stays 0 and `crisismerge` stays 16. Nothing new is persisted but the value of `usermerge` between an install and the next merge call, which an older build overwrites with its own.

**Interrupted batches.** A killed process leaves levels under 14 and at most some merges half done, which FTS5 carries on. An index left one segment short of a cascade by an earlier build is merged in steps by the next install before it inserts anything. No app call is needed for either.

**With REM-022's totals.** The steps only rewrite segments; the averages record bm25 ranks with is not theirs, and deletes still go through `ranking_totals::delete_entries`. The merge call still recounts once before its first step.

**Unchanged:** every exported function and Kotlin file. `SearchMergeSchedule` still asks for one merge after a batch.

## Tests

- `library::tests::batch_merge` (new; a few seconds). FTS5 is given `hashsize` 1 and `pgsz` 64, so that 40-article packs behave as real ones do, and the pages each transaction writes are counted from SQLite's statement trace. `no_install_of_a_batch_pays_for_a_merge_cascade` allows one transaction four packs' index; before the fix the 7th pack wrote seven. `an_index_about_to_cascade_is_merged_in_steps_by_the_next_install` starts from 15 segments on levels 0 and 1. Both failed in commit `1a460382`. The other two cover deletes during a half-done merge and a merge step that fails.
- Three older tests installed ten or more tiny packs and expected no merge at all; they now install fewer.
- Kill sweep: a `paydown` operation (two installs that merge as they go, one of them an update, then the merge), with a kill point before every step and before every step's commit.

## Measurements

`library_ops` (now also reporting, per operation, the longest wait of a thread looking a title up every 10 ms, and the peak sizes of the database and its log). "Before" is master at `7331df4d` (with the REM-022 ranking fix), "after" the same with this change; both binaries carry the same tool. Linux, ext4 on NVMe, `strace` counting `fsync` and `fdatasync`. Fresh: 49 version 3 packs into an empty library. Update: the same version 2 library (49 packs, built by the "before" binary), then the 49 version 3 packs. Version 2 packs were copied from the build card (read-only) to the disk first. Each run once. Wall times depend on load; the byte counts do not.

| | Fresh: before | Fresh: after | Update: before | Update: after |
|---|---|---|---|---|
| Installs, s (all / longest) | 644 / 47.8 | 516 / 16.3 | 461 / 36.3 | 433 / 21.7 |
| Installs, read GB (all) / longest MB | 19.5 / 4,899 | 14.5 / 566 | 21.3 / 4,930 | 17.8 / 748 |
| Installs, written GB (all) / most MB | 15.59 / 2,541 | 16.30 / 650 | 18.18 / 2,588 | 20.10 / 707 |
| Merge after the batch, s | 32 | 41 | 98 | 112 |
| Merge: read / written, GB | 2.91 / 1.98 | 2.48 / 2.83 | 4.75 / 3.45 | 6.55 / 6.26 |
| **Written in all, GB** | 17.57 | 19.13 | 21.63 | 26.36 |
| Syncs (installs / merge / all) | 594 / 87 / 723 | 934 / 133 / 1,109 | 744 / 157 / 908 | 1,138 / 293 / 1,438 |
| Longest wait in an install, ms: median / 90th / max | 888 / 4,625 / 38,571 | 558 / 823 / 965 | 692 / 3,106 / 29,027 | 488 / 885 / 1,185 |
| Longest wait in the merge, ms | 703 | 444 | 686 | 1,008 |
| Database at start, MB | 0 | 0 | 1,176 | 1,176 |
| Database, peak, MB | 2,291 | 1,226 | 3,335 | 1,982 |
| Log (WAL), peak, MB | 1,151 | 38 | 1,141 | 52 |
| Database and log together, peak, MB | 3,442 | 1,264 | 4,476 | 2,034 |
| Database at end, MB | 1,286 | 1,226 | 1,289 | 1,288 |
| Search segments before → after the merge | 2 → 2 | 13 → 1 | 10 → 2 | 16 → 1 |

Load averages were 6 to 25, from other work on the machine. The "before" merge call had little to merge in the fresh run because the cascade had already done it; most of what it wrote was giving free pages back.

**Peak space.** The log no longer grows to a gigabyte, since no transaction is that large. A fresh batch needs no room beyond its end size and a log of some 40 to 50 MB. An update also holds old entries: they are only marked deleted until 40% of a level is (`deletemerge`, kept by ADR 0013 so that updating a few packs does not rewrite the index), so the database peaked 0.69 GB above where it ended, about half the old index's size and ten article packs' files. Lowering the 40% during a batch would trade more writing for less space; it was not tried.

**Database size after each pack, MB** (update, after): 1175 1185 1210 1238 1258 1284 1311 1337 1360 1385 1410 1436 1465 1486 1496 1504 1523 1536 1555 1574 1585 1606 1620 1655 1679 1706 1707 1707 1707 1707 1707 1707 1707 1707 1707 1707 1707 1711 1738 1761 1784 1808 1833 1856 1876 1899 1923 1953 1981.

**Written by each pack, MB** (update; before, then after):

- 245 252 413 250 291 382 294 254 425 253 405 294 294 419 238 239 246 368 240 250 250 311 217 315 272 448 273 433 304 308 449 315 322 444 308 285 469 299 307 424 289 302 493 293 296 309 462 322 2588
- 250 349 343 344 259 357 354 357 260 350 357 356 283 670 607 384 329 237 327 239 303 216 293 351 329 385 655 652 704 703 680 630 380 384 417 392 323 405 386 278 393 367 328 564 706 695 417 370 363

**Written by each pack, MB** (fresh; before, then after):

- 188 191 330 189 224 340 225 202 359 196 226 355 233 355 184 180 202 325 186 213 190 159 322 245 207 399 246 244 373 245 397 248 260 400 250 261 413 242 277 361 261 247 244 410 238 284 414 290 2540
- 185 270 252 253 244 296 288 241 266 285 296 290 231 555 543 367 272 186 265 214 250 185 235 285 290 325 327 241 329 524 617 570 351 347 315 296 333 321 349 232 332 314 292 455 612 649 427 282 388

**Answers.** `library_ops dump` (138 result lists and every 53rd article; every pack, article and title row): all four libraries (fresh and updated, before and after) gave byte-identical `answers.txt` and `state.txt`. Merge order changes no rank: bm25 reads totals that merging does not touch.

## Kill sweep

A new operation, `paydown` (installs over an index already close to a cascade, then a merge), runs bounded steps in the middle of installs; in one run it made 51 steps, 30 of which left a merge half done. Both kill points of a step (before its transaction, and just before its commit) are in the sweep.

Long mode, release build, `WIKI_KILL_SWEEP=long` with `paydown, install, adopt, update, replace, batch, remove, merge, recount`, run on the branch before it was rebased over the offline and Android commits (which do not touch `wiki-store`):

| Operation | Step kills (one index file / split) | Timed kills, each | Log cuts (one / split) |
|---|---|---|---|
| paydown | 83 of 115 / 83 of 115 | 200 | 308 / 378 |
| install | 50 of 50 | 200 | 238 / 322 |
| adopt | 10 of 10 | 200 | 114 / 144 |
| update | 43 of 43 | 200 | 204 / 294 |
| replace | 41 of 41 | 200 | 192 / 278 |
| batch | 72 of 2,223 | 200 | 274 / 358 |
| remove | 2 of 2 | 200 | 64 / 124 |
| merge | 4 of 4 | 200 | 334 / 502 |
| recount | 5 of 5 | 200 | 388 / 556 |

All passed. No run with one index file needed a repair. Runs with the index in its own file asked for up to 17 (paydown), which is the known behaviour of that layout (REM-009.5, Observed 2); neither app uses it. The step kills of `paydown` and `batch` are a sample, not every step.

## Not measured

- **The phone**: times, FUSE syncs, memory. The longest lock hold there is unknown.
- **exFAT**, a full or nearly full card, and power loss (the log-cut states of the sweep are the only stand-in).
- Image volumes, removals, the split index layout at full size, and desktop.
- A single pack much larger than these, or articles much longer: the four steps a batch are a fixed number, and past them only the 14-segment rule holds the levels down.
- The write budget: whether these bytes are R-021's "small multiple" remains the owner's to judge.

## To repeat

```sh
cargo build --release -p wiki-store --example library_ops --locked
OPS=target/release/examples/library_ops   # V2, V3: directories of the 49 article packs
$OPS F batch $V3/*.wpack                  # fresh
$OPS L batch $V2/*.wpack && $OPS L batch $V3/*.wpack   # update
$OPS L dump out
```

The version 2 packs are on the build card under `foundation-wikipedia/`: maths, physics, cs and biology in `series-v2-core-2026-12-23`, chemistry in `series-v2-signed`, earth and space in `series-v2-earthspace` (leave out the image volumes).

## Still stale

`UPDATE_SEARCH_ALLOWANCE_BYTES` in `UpdateAll.kt` still allows 64 MiB of index room a pack, and its comment says a batch grew the index by 2 GB. The allowance is now generous; it was not changed.
