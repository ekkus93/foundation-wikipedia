# REM-021.6: what updating a pack costs, and why

[On the A54](REM_021_6_A54_UPDATE_TO_VERSION_3_2026-12-25.md), updating 49 packs from version 2 to version 3 took 102 minutes of installs against 42 for [a fresh import of version 2](REM_021_6_A54_BOUNDED_MERGE_IMPORT_2026-12-25.md), and wrote 25.9 GB against 16.7. Host only here; nothing was run on the phone, and no checklist box is ticked.

## Summary

- The host reproduces the phone's byte counts: 16.67 GB fresh version 2 (phone 16.68), 25.93 GB update (phone 25.9).
- Of the 9.3 GB an update writes beyond a fresh version 2 import, **2.5 GB is the bigger version 3 packs** and **6.8 GB is the update path**.
- One part of that was plainly avoidable: an article whose search entry does not change was deleted from the index and written again. **It now keeps its entry.** In this update that is 74,153 of 233,145 articles (32%).
- Result on the host: **25.93 → 23.22 GB written (−10%)**, syncs 1,435 → 1,294. Two things got worse: the final merge (3.69 → 4.29 GB) and the database's peak size (1,575 → 1,677 MB).
- Most of what is left is the cost of replacing 68% of the index's entries while the old ones stay searchable.
- Host times could not separate the two builds (see below), so no speed-up in seconds is claimed.

## Method

`library_ops` (release, Linux, ext4 on NVMe), the 49 article packs of each version, the library of the update built by a fresh version 2 import with its merge. Syncs by `strace` (`fsync`, `fdatasync`). Other work ran on the machine throughout (load average 3 to 49), so **bytes and syncs are the results; seconds are not comparable between runs**.

Phases were measured with temporary instrumentation, not committed (`tmp/update-cost/instr.patch`, `instr-phase.rs`): wall time and `/proc/self/io` `wchar` around each step, with checkpoints run by hand so that their writes have a line of their own. Its totals match the uninstrumented runs within 1%.

## Where the bytes go (before the change; one run each)

| Phase, over 49 packs | Fresh v3: GB (s) | Update v2 → v3: GB (s) | Extra GB |
|---|---|---|---|
| Copying the pack into the library (by difference) | 3.54 | 3.53 | 0 |
| Title rows | 2.13 (19) | 2.35 (19) | 0.22 |
| Article rows | 0.22 (18) | 0.34 (23) | 0.12 |
| New search entries: tokenizing | 0 (98) | 0 (98) | 0 |
| Article batch commit (new segments, rows) | 1.78 (11) | 1.91 (12) | 0.13 |
| Merge steps during installs | 3.86 (78) | 5.84 (149) | **1.98** |
| Checkpoints during installs (log to database) | 4.81 (50) | 7.43 (56) | **2.62** |
| Publish: marking old entries deleted | 0 | 0.07 (5) | 0.07 |
| Removing the old pack's rows | 0 | 0.83 (10) | **0.83** |
| **All installs** | **16.34** | **22.30** | **5.96** |
| Final merge, with its checkpoints and reclaim | 2.85 | 3.38 | 0.53 |
| **All** | **19.19** | **25.68** | **6.49** |

- **Deleting is cheap; carrying the deleted is not.** A `contentless_delete` delete writes a tombstone (0.07 GB, 5 s in all). The old entry stays in its segment until a merge rewrites it, so merges work over old and new together, and FTS5 rewrites a large segment once 40% of it is deleted.
- **Checkpoints** copy every page the other phases wrote to the log, so their extra follows the merge steps' and row removal's.
- **Removing the old rows** is one `DELETE` of the pack, cascading to articles and titles: B-tree pages, not search.
- **Not causes:** secure delete is off, the triggers only clear a flag, image tables are empty for these packs, and the `replacements` record is one row.

## What differs between version 2 and version 3

All 233,145 articles have the same revision and **byte-identical frames**. Only the record table's titles differ: version 3 adds redirect names (233,145 → 1,042,326 title rows). A search entry is made of the article and its redirect names, so it changes exactly for the articles that gained a name: 158,992. The other 74,153 are the same.

## The change

An entry is made of the article decoded from its frame and the pack's titles for that page. When the copy that wins now has the same frame digest as the entry's holder and the same titles, the install writes nothing for that article, and the transaction that publishes the pack **moves the entry**: the old article row gives up its `fts_rowid` and the new one takes it (`index_articles`, `take_over_entries`, in `library.rs`).

- **Correctness.** The entry is untouched, so bm25's totals are too. It moves in the same transaction that makes the pack readable, so a crash leaves the old state or the new. The writer lock, held from the comparison to publishing, keeps every other change to entries out.
- **Not reused** while search needs a rebuild: the old rows may be in another format. Otherwise the reuse relies on `SEARCH_FORMAT` being raised whenever a row's content changes, as that constant already requires.
- No schema, pack format, export or Kotlin change.

Tests (`library::tests::update_cost`, committed failing first): an update writes and deletes only the entries that change, keeps the others' rowids, and answers with the same ranks to the bit as a fresh install and as a rebuild; an identical winning copy in another pack takes the entry over, and removing it writes the next one's. The kill sweep's `update`, `batch` and `paydown` operations update a family in which two thirds of the pages are unchanged, so they cross the new step. The long sweep (release, `WIKI_KILL_SWEEP=long`, `paydown, install, adopt, update, replace, batch, remove, merge, recount`, both index layouts, step kills, 200 timed kills each and log cuts) passed once; the step kills of `batch` and `paydown` are a sample.

## Before and after

| | Fresh v3 before | Fresh v3 after | Update before | Update after |
|---|---|---|---|---|
| Runs | 1 | 1 | 2 | 1 |
| Written in installs, GB | 16.30 | 16.30 | 22.25 | 18.93 |
| Written in the final merge, GB | 2.83 | 2.83 | 3.69 | 4.29 |
| **Written in all, GB** | 19.13 | 19.13 | 25.93 | **23.22** |
| Most written by one install, MB | 650 | 650 | 731 | 745 |
| Syncs (installs / merge / all) | 934 / 133 / 1,109 | 934 / 133 / 1,109 | 1,249 / 179 / 1,435 | 1,081 / 206 / 1,294 |
| Database peak / final, MB | 1,226 / 1,226 | 1,226 / 1,226 | 1,575 / 1,288 | 1,677 / 1,294 |
| Log peak, MB | 43 | 43 | 51 | 51 |
| Installs, s (load varied) | 484 | 381 | 392, 474 | 391 |
| Median / max a pack, s | 10.0 / 14.9 | 7.6 / 12.6 | 7.4 / 16.2, 8.7 / 20.1 | 7.2 / 18.4 |
| Final merge, s | 27 | 30 | 40, 47 | 65 |

Fresh version 2, before: 16.67 GB, 947 syncs, peak and final 1,153 MB.

**Answers.** `library_ops dump` of the updated library and of a fresh version 3 install (138 result lists, every 53rd article, every pack, article and title row, and bm25's totals) were byte-identical, before and after.

**Why the merge and the peak grew.** With a third fewer entries deleted, segments reach 40% deleted later, so fewer are rewritten during the batch: cheaper installs, more dead entries left for the final merge.

## Settings tried and not changed

Temporary builds, one update run each with the change above.

| | 40% (as is) | rewrite at 20% | rewrite at 80% |
|---|---|---|---|
| Written in installs / merge / all, GB | 18.93 / 4.29 / 23.22 | 22.09 / 3.70 / 25.79 | 16.64 / 6.52 / 23.15 |
| Database peak, MB | 1,677 | 1,438 | 2,090 |

`deletemerge` moves work between the installs, the final merge and temporary space; it does not remove it. 40% stays.

## Expected on the phone (not measured)

- About 2.7 GB less written for this update. Installs should be somewhat shorter; the final merge is likely to be **longer** (it wrote 16% more on the host). The phone took 2.4 times a fresh import's time for 1.55 times the bytes, so bytes alone do not predict it. I would not promise more than a modest gain overall for version 2 → 3.
- The owner's 20 version 2 packs take the same path once. The share of unchanged entries depends on how many of their articles gain a redirect name.
- **Later updates** between packs made by the same builder should gain much more: an article whose revision, rendering and redirect names are unchanged now costs no index work at all. A builder change that alters stored frames removes that gain. Not measured at full scale: there is no second snapshot to test with.

## Remaining, and proposals

Left as inherent in the present design: rewriting the changed entries (68% here), removing and adding the article and title rows, and merging over dead entries.

**For the owner to decide**

1. **A larger log before each checkpoint** (`CHECKPOINT_PAGES` 8,192 → 24,576). Update, one run: 23.22 → 22.15 GB and **syncs 1,294 → 646**; log peak 51 → 110 MB. Syncs are expensive on an SD card, but each checkpoint is then three times as long with the database held, and searches on the phone already wait up to 18 s during installs. It also affects fresh installs and every other write. It needs a phone run before it lands.
2. **Redirect names indexed apart from the body** would have left every body entry of this update in place. It is an index format change (every library rebuilds) and changes ranking. Not recommended for a one-time version 2 → 3 step.

## Not covered

- The phone, exFAT, a nearly full card, power loss.
- Image volumes, single-pack update, the split index layout at full size.
- The update's peak is now 100 MB higher; `UPDATE_SEARCH_ALLOWANCE_BYTES` (64 MiB a pack) still covers it.
