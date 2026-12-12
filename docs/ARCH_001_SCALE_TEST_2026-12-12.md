# ARCH-001: library scale test (ADR 0012), 2026-12-12

ADR 0012 asks for a scale test: "a library of 100,000 synthetic images and 500 packs. Lookups, listing and start time must not grow with pack count beyond index depth."

## Method

`crates/wiki-ffi/examples/scale_probe.rs` builds the library and times it, deterministically:

```
cargo run --release -p wiki-ffi --example scale_probe -- <empty-dir> 500 100 100000
```

- **Images:** 50 image volumes of 2,000 images each (100,000 distinct 300-byte PNG-headed images). They are installed first.
- **Articles:** 500 article packs of 100 articles each (50,000 articles). Each article has 60 words drawn from a 5,000-word vocabulary and shows 2 images. Each pack names all 50 volumes.
- **Install:** packs are built, then installed one at a time with `Library::install_file`. The file is moved into the library and checked, indexed and published.
- **Checkpoints:** at 10, 50, 100, 250 and 500 packs, the library is closed and reopened (start), the pack list is read, and then the probe times:
  - 200 random title lookups, each followed by an article open and a read of one of its images;
  - 50 two-word searches (all words, then any word if nothing matched).

  Times are median and 95th percentile.

Machine: the development desktop (x86-64, NVMe, ext4), release build.

## Found: install time grew with the library

On the first run, per-pack install time (mean of the last 10 installs) went from 24 ms at 10 packs to 218 ms at 500 packs:

| packs | 10 | 50 | 100 | 250 | 500 |
|---|---|---|---|---|---|
| install ms | 24 | 33 | 54 | 79 | 218 |

Cause: publishing a pack cleared the search entries its articles take over with:

```
UPDATE articles SET fts_rowid=NULL WHERE pack<>?1 AND … AND EXISTS (…)
```

That statement is driven by every other pack's articles. SQLite's plan was `SCAN articles`, a whole-table scan on each install. With real packs of about 5,000 articles, that is millions of rows per install at full scale.

Fix: the statement is now driven by the new pack's articles:

```
WHERE rowid IN (SELECT o.rowid FROM articles n JOIN articles o … WHERE n.pack=?1 …)
```

The plan is now `SEARCH n USING INDEX articles_by_pack`, then the `(project, page_id)` key, then rowid. The winner, takeover and supersede tests in `wiki-store` pass unchanged.

## Result after the fix

| packs | articles | open ms | list ms | install ms | title µs (p50/p95) | article µs | image µs | search µs |
|---|---|---|---|---|---|---|---|---|
| 10 | 1,000 | 2 | 0 | 18 | 45 / 60 | 99 / 126 | 63 / 81 | 256 / 308 |
| 50 | 5,000 | 2 | 0 | 19 | 48 / 64 | 103 / 133 | 60 / 76 | 202 / 771 |
| 100 | 10,000 | 2 | 0 | 24 | 47 / 62 | 100 / 130 | 59 / 74 | 210 / 1,554 |
| 250 | 25,000 | 4 | 1 | 28 | 53 / 68 | 110 / 137 | 63 / 77 | 264 / 3,815 |
| 500 | 50,000 | 6 | 3 | 19 | 53 / 68 | 110 / 134 | 62 / 77 | 500 / 733 |

- **Title, article and image lookups** stay flat from 10 to 500 packs: index depth only. Image reads are flat across all 100,000 images in 50 volumes. Installing the 50 volumes took 4.2 s.
- **Install** per pack is flat (18–28 ms for 100 articles).
- **Search** time follows how many articles match a query (one library-wide FTS index), not pack count. The p95 outliers are queries that fell back to any-word matching with many hits.
- **Start (open) and listing** grow linearly but slightly: 6 ms and 3 ms at 550 installed packs (500 article packs and 50 volumes). Opening checks each pack's file is present, and listing returns one row per pack. Both are inherently one step per pack; neither reads a pack's contents.
- `library.sqlite` with its WAL was 85 MB at 500 packs.

## Not covered here

- **The phone and its card.** On the A54's exFAT card behind FUSE, each existence check at open costs far more than on this desktop. Start time at full scale must be measured there, as ADR 0012's A54 validation requires, with the real core-science library.
- **Real article sizes.** Real packs have about 5,000 longer articles each. The FTS index and install time per pack will be larger; the A54 run measures them.
