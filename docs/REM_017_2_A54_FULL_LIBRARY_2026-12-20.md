# REM-017.2: the complete science library on the A54 (2026-12-20)

**Remediation ID / requirement:** REM-017.2 / [R-017](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-017).

These are measurements only, with no budget judgement; budgets are the owner's (REM-017.5).

## Device and build

| | |
| --- | --- |
| Phone | Samsung Galaxy A54 (`SM-A546E`, serial `R5CW31AX4FL`), Android 17, build `A546EXXUNGZJ5`, 5.3 GB RAM |
| Library storage | The phone's microSD card, exFAT, mounted through Android's FUSE layer |
| App | Signed release APK (certificate SHA-256 `4b4687ed…8889`). Built from `master` at `4d0c92c6` plus the timing log lines committed with this doc. It was installed over the existing release build, keeping its data. |
| Method | `adb` from the development computer, phone on USB power, battery at 100%. Times are the app's own `Log.i` lines unless stated. |

## The library measured

The owner's library, read from the phone's `library.sqlite` (a read-only copy pulled with `adb`):
- **Packs:** 75, all `ready`, all `official:foundation-wikipedia`.
- **Articles:** 233,145, all searchable.
- **Images:** 413,521.
- **Size:** 28.40 GB.

| Subject | Article packs | Articles | Image volumes | Images | Bytes |
| --- | --- | --- | --- | --- | --- |
| Maths | 6 | 29,352 | 4 | 47,681 | 3.90 GB |
| Physics | 4 | 18,344 | 3 | 40,167 | 3.05 GB |
| Computer science | 2 | 6,250 | 1 | 6,443 | 0.40 GB |
| Biology | 14 | 69,586 | 6 | 93,891 | 6.94 GB |
| Chemistry | 7 | 31,613 | 2 | 56,893 | 2.29 GB |
| Earth and space | 16 | 78,000 | 10 | 168,446 | 11.81 GB |
| **All** | **49** | **233,145** | **26** | **413,521** | **28.40 GB** |

These counts match the built series in `REM_013_1_SCIENCE_SERIES_RECEIPTS_2026-12-20.md` exactly: 233,145 articles packed across the six subjects.

**Pack identity digests:** in the phone's database; the maths, physics, CS and biology packs are also in the backup's `SHA256SUMS` (REM-013.1).

## Results

| Measure | n | p50 | p95 | Range |
| --- | --- | --- | --- | --- |
| Cold start to first frame (`am start -W -S`, `TotalTime`) | 13 | 0.66 s | 1.07 s | 0.53–1.12 s |
| Library open after launch (the app's log) | 11 | 3.30 s | 4.58 s | 2.38–4.58 s |
| Search, a query's first run | 20 | 0.24 s | 4.40 s | 0.11–4.76 s |
| Search, the same query again | 20 | 28 ms | 85 ms | 17–195 ms |
| Article read from the pack (`openReaderPage`) | 19 | 39 ms | 172 ms | 15–195 ms |
| Page shown (WebView load to `onPageFinished`) | 19 | 99 ms | 1.25 s | 48 ms–1.44 s |
| Image read from a volume (each) | 118 | 39 ms | 74 ms | 12–89 ms |
| Pack list (75 packs) | 6 | 22 ms | 26 ms | 16–26 ms |

**What these mean:**
- **Searchable start:** first frame plus library open, about **4–5 s** after a cold start. The library open is the larger share, every time.
- **Opening the library:** two of the first six launches were killed after 4 s without logging it, so the coldest opens take longer than that. The 11 logged opens used gaps of 12 s.
- **The first search after a launch:** took 4.2–4.4 s each time it was measured ("photosynthesis" twice and "Photosynthesis" once). This looks like a one-time cost of the first search, not of that query.
- **Slow first runs:** the other slow first runs are common multi-word queries with large match sets: "speed of light" 4.76 s, "prime number" 4.40 s, "mitochondria" 2.07 s. This is the ranking cost REM-017.3 profiled: every matching row is scored before the top 20 are kept.
- **Repeat searches:** fast because SQLite's pages are already in memory.
- **Article opens:** each searched an exact title and opened the first result. The two slowest pages were the largest documents, "Prime number" (650 K characters) and "Speed of light" (661 K characters).
- **Image reads:** each image, from a volume of up to 1 GiB on the card.

## Install times

Not re-measured here. From earlier evidence on this phone:
- The 40 packs of maths, physics, CS and biology took about 49 minutes (`ARCH_001_A54_SERIES_LIBRARY_2026-12-12.md`).
- Per pack, the median was 52–132 s depending on kind.

## Not measured

- **Internal storage:** the phone has 13 GB free internally, and the library is 28.4 GB, so the complete library can't be measured there. A subset on internal storage would need an owner decision on which subset.
- **Cold page cache:** the phone isn't rooted, so its file cache can't be dropped. "First run" means the first time in this session, not a cold cache.

## Raw data

The raw data was kept outside the repo, in `tmp/a54-perf/`: `search-runs.tsv`, `open-runs.tsv` and `packs.tsv`.
