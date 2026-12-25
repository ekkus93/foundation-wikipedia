# REM-021.6 / REM-022.5 (host): updates, removal and reader delays on the full library

Host measurements for [R-021](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-021) and [R-022](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-022). No store behaviour was changed, nothing was measured on the phone, and no checklist box is ticked.

## Summary

- **Updates into a full library** (49 packs, version 2 → 3, one batch): 15 min of installs, then a 2.7 to 3.3 min merge. 18.2 GB written by the installs and 3.4 GB by the merge. Cost per pack is flat, with one exception below.
- **Removal** is cheap: 0.4 to 1.0 s and 23 to 71 MB written a pack; 14 packs in 9.5 s. Pack files are freed at once; the database is not shrunk (39 MB of 1,286 after removing about a third of the library).
- **Readers are blocked for user-visible times** while the library changes: up to 1.7 s by a removal, usually 0.4 to 1 s and once 4.9 s by an article batch of an install, and up to 0.9 s by a merge step.

## Defects found

1. **The 49th pack of a batch rewrites about a gigabyte.** One install read 4.9 GB and wrote 2.6 GB (others: about 0.25 and 0.29 GB), grew the database by 1.0 GB and took 41 to 84 s. It happened in the update batch (twice, byte for byte) and in a fresh import of the 49 version 3 packs.
2. **An update batch needs about 2.3 GB of free space that it gives back afterwards.** The database grows from 1.18 GB to 3.33 GB before the merge, and ends at 1.29 GB.
3. **Search answers drift after updates and removals and stay wrong.** An updated library does not answer like a fresh one holding the same packs: 51 of 138 result lists differ. Only a full index rebuild (13.6 min here) restores them.
4. **Readers wait for writers** (measurement C).

## Conditions

- Linux host (Debian, 16 threads, CPU boost off), ext4 on NVMe. Load average 7 to 82 throughout, from other builds.
- **Robust:** byte and sync counts, file and database sizes, equality checks. The update batch was run twice and its per-pack bytes agreed within a few bytes.
- **Not robust:** wall times. The same pack took 41 s and 84 s in two runs; the fresh imports below (17 and 8 min of installs) mostly differ by load.
- **Says little about the phone.** The phone's card is exFAT behind FUSE and many times slower than this disk, and its memory cache is smaller. Times here are no estimate of times there; the ratios of bytes probably carry over.
- Commit `4fdac115` (`master` when measured) plus the measurement example. The tool was built in this worktree's own `target/`. `master` has since moved; its changes to `wiki-store` (saved-article ranking, a failed-install clean-up, tests) were not measured.
- Packs: the 49 signed article packs `enwiki-{biology,chemistry,cs,earthspace,maths,physics}`; version 3 (3.50 GB) from the redirect series, version 2 (3.48 GB) from the build card. No image volumes except in C.

## Method and commands

`crates/wiki-store/examples/library_ops.rs` (new; built by `--all-targets`, never run by tests). `batch` runs installs and removals and then one search merge, as the Android app does for a batch; `dump` writes every pack, article and title row and the answers to 69 queries at limits 20 and 100 (138 lists) plus every 53rd article; `read` measures a stream of reads while something else runs; `rebuild` rebuilds the index.

```sh
cargo build --release -p wiki-store --example library_ops --locked
OPS=target/release/examples/library_ops   # V2, V3: the pack directories
$OPS L batch $V2/*.wpack                  # A: version 2 library
strace -f -qq --seccomp-bpf -e trace=fsync,fdatasync,statx -o a2.strace \
  $OPS L batch $V3/*.wpack                # A: the update batch
$OPS L dump dump-updated
$OPS F batch $V3/*.wpack && $OPS F dump dump-fresh
cmp dump-fresh/state.txt dump-updated/state.txt
cmp dump-fresh/answers.txt dump-updated/answers.txt
$OPS F batch -enwiki-cs-01                # B: then -enwiki-earthspace-14, then the 14 biology packs
$OPS F batch <the 16 removed packs>       # B: reinstall
$OPS F rebuild
$OPS F read idle:60 search:60 remove:enwiki-maths-04 install:$V2/enwiki-maths-04.wpack \
  install:$V3/enwiki-maths-04.wpack merge idle:30        # C1
$OPS L read install:<each version 3 pack> merge           # C2
```

Syncs are `fsync` and `fdatasync` calls, counted per operation from the `strace` output. "Read" and "written" are `rchar` and `wchar` of `/proc/self/io`, so they include what the page cache served and the pack copy. Lock attribution in C used an uncommitted patch that printed every hold of the database mutex over 100 ms with its caller.

## A. Updating all 49 packs in a full library

Before: the version 2 library, merged (233,145 articles).

| | Installs (49) | Merge after the batch |
|---|---|---|
| Time | 896 s | 197 s (164 s in the first run of the same batch) |
| Read | 21.3 GB | 4.7 GB |
| Written | 18.2 GB | 3.4 GB |
| Syncs | 744 | 157 |

| | Before | Peak (after the last install) | After merge and close |
|---|---|---|---|
| Database bytes | 1,175,810,048 | 3,334,688,768 | 1,288,740,864 |
| Free pages | 10,363 | not read | 19,664 |
| Library directory, bytes | 4,651,784,589 | 6,906,065,568 | 4,793,008,800 |
| Search segments | 2 | 10 (34 one pack earlier) | 2 |

**Does cost grow across the batch?** Not in the ordinary installs. Without the last one, the last third reads and writes about 370 and 355 MB a pack against 326 and 310 for the first third. With it, the last third averages 654 and 494 MB. Times fell across the batch in this run, which is load, not the library.

**The last install.** Every third pack or so costs about twice the others (about 0.5 GB read, 0.4 written): FTS5 merging a level that reached 16 segments, its `crisismerge`, which runs inside an insert even with `automerge` off. Those were 15 before `physics-04`; the 16th fills the next level, which is then merged in the same insert, inside one article batch's transaction. That explains the figures (inferred from the counts and sizes; the levels were not decoded). The cost is that of everything the batch has added so far, so it grows with the batch, and a longer batch or a library that is never merged would reach a larger level still. Smaller batches, or a bounded merge now and then during a large batch, would avoid it; neither was tried.

**Result.** Exactly 49 packs, all version 3, and every pack, article (with its frame digest) and title row is identical to a fresh version 3 library. **The search answers are not** (below). The 4,399 sampled articles open identically.

Per pack (seconds; MB read; MB written; syncs), version 2 → 3:

| Pack | s | read | written | syncs |
|---|---|---|---|---|
| biology-01 | 29.9 | 223 | 246 | 13 |
| biology-02 | 25.8 | 221 | 253 | 13 |
| biology-03 | 23.8 | 524 | 413 | 18 |
| biology-04 | 25.2 | 221 | 251 | 14 |
| biology-05 | 22.9 | 259 | 291 | 15 |
| biology-06 | 22.1 | 497 | 383 | 14 |
| biology-07 | 25.0 | 265 | 295 | 15 |
| biology-08 | 26.4 | 225 | 254 | 14 |
| biology-09 | 21.7 | 548 | 425 | 15 |
| biology-10 | 11.6 | 224 | 254 | 14 |
| biology-11 | 17.7 | 519 | 406 | 16 |
| biology-12 | 22.1 | 261 | 294 | 16 |
| biology-13 | 22.5 | 267 | 294 | 15 |
| biology-14 | 25.9 | 533 | 419 | 16 |
| chemistry-01 | 11.3 | 216 | 238 | 13 |
| chemistry-02 | 9.8 | 217 | 239 | 13 |
| chemistry-03 | 7.4 | 223 | 246 | 13 |
| chemistry-04 | 12.6 | 484 | 368 | 13 |
| chemistry-05 | 12.5 | 219 | 240 | 13 |
| chemistry-06 | 18.0 | 229 | 251 | 13 |
| chemistry-07 | 15.7 | 232 | 251 | 13 |
| cs-01 | 16.0 | 428 | 311 | 11 |
| cs-02 | 14.3 | 187 | 217 | 13 |
| earthspace-01 | 28.6 | 291 | 316 | 15 |
| earthspace-02 | 29.1 | 246 | 272 | 13 |
| earthspace-03 | 29.0 | 581 | 449 | 16 |
| earthspace-04 | 25.7 | 247 | 274 | 14 |
| earthspace-05 | 28.0 | 566 | 433 | 16 |
| earthspace-06 | 16.5 | 276 | 304 | 16 |
| earthspace-07 | 17.9 | 278 | 308 | 16 |
| earthspace-08 | 37.0 | 581 | 450 | 18 |
| earthspace-09 | 28.7 | 287 | 316 | 16 |
| earthspace-10 | 17.4 | 286 | 322 | 16 |
| earthspace-11 | 16.4 | 570 | 444 | 16 |
| earthspace-12 | 10.9 | 282 | 309 | 16 |
| earthspace-13 | 15.8 | 259 | 285 | 14 |
| earthspace-14 | 13.5 | 598 | 469 | 19 |
| earthspace-15 | 25.1 | 278 | 300 | 16 |
| earthspace-16 | 26.2 | 281 | 308 | 16 |
| maths-01 | 25.7 | 540 | 424 | 16 |
| maths-02 | 9.9 | 245 | 290 | 16 |
| maths-03 | 9.1 | 254 | 302 | 16 |
| maths-04 | 16.1 | 608 | 494 | 21 |
| maths-05 | 12.2 | 249 | 294 | 16 |
| maths-06 | 12.8 | 253 | 297 | 16 |
| physics-01 | 13.4 | 265 | 309 | 16 |
| physics-02 | 21.2 | 584 | 463 | 16 |
| physics-03 | 14.4 | 277 | 323 | 16 |
| physics-04 | 83.7 | 4930 | 2588 | 19 |

For comparison, installing into an empty library: the 49 version 2 packs took 977 s and 10.8 GB written (435 syncs), then 106 s and 2.5 GB for the merge; the 49 version 3 packs took 503 s and 15.6 GB written (594 syncs, load much lower), with the same cascade at `physics-04` (4.9 GB read, 2.5 written), and a closing call that merged nothing but wrote 2.0 GB giving free pages back.

## B. Removal

From the fresh version 3 library; each row is one batch followed by the merge call.

| Batch | Pack bytes | Time | Read | Written | Syncs | Merge call | Database after |
|---|---|---|---|---|---|---|---|
| `cs-01` (smallest) | 46 MB | 0.43 s | 23 MB | 23 MB | 1 | nothing to do | −1.5 MB |
| `earthspace-14` (largest) | 80 MB | 0.56 s | 31 MB | 31 MB | 1 | nothing to do | −2.5 MB |
| Biology, 14 packs | 1,039 MB | 9.5 s | 546 MB | 691 MB | 34 | 0.3 s, nothing to merge | −35 MB |

- A removal is one transaction and one sync.
- **Files** are returned at once: the library directory went from 4,790 to 3,585 MB.
- **Database pages** are not. A removal only marks index entries deleted, and no segment reached the 40% at which FTS5 rewrites one, so about 19,000 pages stayed free (under the amount the store keeps) and the dead entries stayed in the index. This matches the schema 8 design. Cost does not grow with the library: the 14 removals took 0.4 to 1.0 s each with no trend.
- **Against a library that never had them** (33 packs installed fresh): rows identical, 60 of 138 result lists differ.
- **Reinstalling** the 16 packs: 143 s, 4.8 GB written, 210 syncs, then a 105 s merge (3.6 GB) to one segment. Rows identical to the original; 48 of 138 lists differ.

## Search answers drift

| Compared | Result lists that differ (of 138) | Of the 69 at limit 20 | Limit-20 lists that differ in the top five |
|---|---|---|---|
| Updated against fresh | 51 | 20 (12 with a different set of hits) | 3 |
| Removed and reinstalled against original | 48 | 16 (7) | 3 |
| Removed against never had | 60 | 21 (7) | 2 |

The first hit was the same in all of them. For example, "Pythagorean theorem" swaps places 4 and 5.

**Cause.** The index is FTS5 with `contentless_delete=1`. A delete adds a tombstone, and SQLite 3.46's `sqlite3Fts5StorageDelete` then updates neither the document count nor the token totals that `bm25` ranks with (the non-contentless path does). A merge does not reset them either. After removing and reinstalling the 16 packs the index counted 310,703 documents for 233,145 live entries. The count only grows: every update of a pack adds its articles again. A word's document frequency counts live entries only, so the inverse document frequency of every word is overstated, by different amounts.

`rebuild_search` resets it: the rebuilt library (233,145 counted) answered all 138 lists exactly as the fresh one. It took 816 s, read 12.5 GB, wrote 11.5 GB and left the database at 2.3 GB until the next merge call, so it is not something to run after every update.

The [REM-021.3](REM_021_3_INGEST_WRITE_PATH_2026-12-24.md) note that a rebuild only moves ranks "in their last digits" holds for its small test, not at this scale.

Failing test, ignored until decided: `library::tests::ingest::an_update_leaves_no_deleted_entries_in_the_ranking_totals`.

## C. Readers during long operations

### What the database lock covers

`Library` has one connection behind one `Mutex`, and takes it for:

| Holds it | Includes |
|---|---|
| `article_with_source` (article open) | the SQL, **and** reading the frame from the pack file, hashing and decoding it |
| `lookup_title`, `article_pack`, `packs`, `missing_images`, saved-article reads | the SQL |
| `image` | only the row lookup; the file read and hash are outside |
| Search (`title_hits`, `ranked`, the common-word counts) | each whole statement; one search takes the lock several times |
| Install | each batch of 256 titles or articles (with whatever FTS5 merges inside that insert), publishing |
| Removal (including the old version after an update) | the whole transaction |
| Search merge, page release | each step |
| Open, rebuild | the health check; the rebuild (not measured here) |

Not behind it: copying and verifying the pack, preparing article rows, reading image files, sanitising HTML, chat history (its own database). A second mutex (`writer`) serialises installs, removals and merge steps; readers never take it. `OfflineLibrary::search` also calls `article_pack` once per hit, so one search can wait several times.

### Method

One thread cycles through article open, title lookup, image read and a rare-word search, 10 ms apart, while another does the long operation. Milliseconds are p50 / p95 / p99 / max. A short operation collects few reads, because a blocked reader issues none meanwhile, so percentiles there understate the wait; the maximum is the figure to read.

### C1: single operations (two runs, load 19 to 29)

Idle library, run 1 (1,112 reads of each kind):

| | open | title | image | rare-word search |
|---|---|---|---|---|
| Idle | 0.51 / 1.2 / 3.9 / 10 | 0.22 / 0.55 / 2.0 / 5.5 | 0.29 / 0.75 / 2.7 / 17 | 32 / 106 / 141 / 174 |
| During 60 s of `"the"`, limit 100 | 0.58 / 31 / 40 / 84 | 0.18 / 24 / 42 / 57 | 0.25 / 18 / 37 / 54 | 29 / 72 / 87 / 151 |
| During installs of one pack (6) | 0.59 / 220 / 446 / 3,309 | 0.20 / 51 / 473 / 724 | 0.29 / 122 / 278 / 550 | 54 / 283 / 625 / 2,606 |

In run 2 the same three rows' maxima were: idle 17 / 11 / 11 / 210; `"the"` 176 / 119 / 104 / 413; installs 2,316 / 626 / 654 / 5,013.

| Operation | Longest read, run 1 / run 2 | Longest single hold, run 1 / run 2, and by what |
|---|---|---|
| Removal (3) | 1.55 / 1.66 s | 1.55 / 1.66 s: the removal transaction |
| Install, fresh (3) | 2.61 / 2.32 s | 2.55 / 2.32 s: one article batch |
| Install, update (3) | 3.31 / 5.01 s | 3.32 / 4.93 s: one article batch |
| Merge after them | 0.34 / 0.90 s | 0.31 / 0.86 s: a page-release or merge step |

The merge step's documented 45 ms is not what a loaded machine shows.

### C2: the whole update batch with the reader running

Load 9 to 25. No image volumes.

| | open | title | rare-word search |
|---|---|---|---|
| During the 49 installs | 0.54 / 197 / 484 / 41,395 | 0.19 / 72 / 390 / 2,384 | 61 / 445 / 869 / 5,289 |
| During the merge (216 s) | 14 / 539 / 1,068 / 1,621 | 13 / 507 / 783 / 957 | 57 / 1,347 / 1,959 / 2,663 |

- **One article open waited 41.4 s**, the longest block found: the article batch of `physics-04` that held the cascading merge of defect 1.
- Across the 49 installs the longest hold of each was 0.7 s at the median and 3.3 s at the 90th percentile; then 5.1, 6.2 and 41.4 s. All of the long ones are article batches.

### A costlier search than `"the"`

`"the"` is cheap: titles alone fill the 100 results, so the body is not ranked (41 ms median). Two queries of common words that no title holds were run on the full version 3 library (after C2's merge):

| Query | One search, p50 / max | Longest open / title / rare-word search meanwhile |
|---|---|---|
| `used also first` | 253 / 377 ms | 335 / 311 / 362 ms |
| `which one other` | 530 / 1,153 ms | 953 / 600 / 1,127 ms |

A reader waits for about one search's ranking statement. On the phone, where ranking a common word takes seconds, so would they.

### The smallest sound fix (not implemented; the lead's and owner's call)

A second, read-only connection for the reads, in WAL mode, so that readers see the last commit while a writer works.

- **The obstacle** is that the store opens with `locking_mode=EXCLUSIVE`, to avoid mapping the `-shm` file through the phone's FUSE layer. In that mode no second connection can read, even in the same process.
- **A way round it:** SQLite's `unix-excl` VFS takes the same exclusive lock against other processes but keeps the WAL index in heap memory, shared by the process's connections. A host check with SQLite 3.46.1 (Python) confirmed it: a second connection read during the first one's write transaction, no `-shm` file was made, and another process got `database is locked`. So: open both connections with `vfs=unix-excl` and drop the pragma. Unproven on Android, on exFAT through FUSE, and with our power-loss and kill tests; Windows has no such VFS and would use an ordinary WAL.
- **What assumes one connection today:**
  - `article_with_source` relies on the lock to keep a removal from deleting the pack file between the row and the read. With two connections a removal needs to wait for readers (an `RwLock` over the files), or the reader must retry.
  - The split index's `TEMP` triggers and `ATTACH` (not used by the apps) are per connection: the writer needs the triggers, the reader the attach.
  - `cache_size` is per connection, so memory use grows by the reader's cache; `temp_store` must be set on both.
  - A long read holds back WAL checkpoints, so the log can grow past its limit for a while.
  - Staged rows are committed before the pack is ready; readers already filter on `state='ready'`, and a test should pin that for every read path.
- **What it would not fix:** readers still share one read connection, so a slow search still delays an article open unless searches get a third. Cheaper partial steps: read the article frame outside the lock, and fix defect 1, which causes the worst stall.

## Not measured

- The phone: times, syncs through FUSE, memory, whether 41 s becomes many minutes there.
- Removal or update with image volumes; a removal that triggers FTS5's delete-merge or releases pages; removal with a second copy of an article to restore (no two packs here share one).
- Cold caches; power loss or process kill; the split index layout; rebuild while reading.
- Whether the 49th-pack merge explains any stall seen on the phone: the 23 December batch had 18 updates, fewer than the 48 it took here.
