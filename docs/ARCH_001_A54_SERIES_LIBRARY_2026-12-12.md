# ARCH-001: the converted core-science series on the A54, 2026-12-12

ADR 0012's A54 validation, first pass: the maths, physics, computer science and biology series, converted from v1 and signed as official, installed on the owner's Galaxy A54 (`R5CW31AX4FL`). The app was the release build from `edabee63` (exact-head CI green), with the library on the phone's exFAT card. Chemistry and earth and space are not built yet.

## Conversion (desktop)

`wiki-pack convert-v2 --sign <publisher key> tmp/series-v2 --subject maths … --subject physics … --subject cs … --subject biology …`

- **Input:** 291 v1 packs (19.5 GB).
- **Output:** 40 packs (14.0 GB), each signed with the pinned publisher key `ee24d083334a607f`:
  - 26 article packs, about 5,000 articles each;
  - 14 image volumes, at most 1 GiB each.
- **Shared images:** 3,349 images used by more than one subject are shipped once.
- **Nothing lost:** no image was missing, and no page or title was dropped.
- **Time:** 19 minutes, reading from the build card.

Every output pack was installed on the desktop into its own empty library (`wiki-pack library-install`, keyring = the app's pinned keys). All 40 installed, verified and showed as official from `foundation-wikipedia`: 4 min 43 s in all.

## Getting the packs to the phone

- **Old library removed:** the old-format library was removed with the app's "Remove old packs" button, about 30 minutes for roughly 110,000 small image files on the card. The old v1 import copies on the card were deleted with the owner's approval.
- **Copy:** the 40 packs were copied to the card with `adb push` (576 s). The SHA-256 of every copy matched its original.

## Install on the A54

The packs were installed with "Import a folder of packs" (one confirmation for all 40). The install started at 02:37:49 and finished at about 03:27, around 49 minutes in all. The app ran in its foreground service throughout; a Google sign-in screen took the foreground mid-run without stopping it.

Times come from the progress line, read every 10 to 15 seconds, so each is accurate to about that.

| packs | count | median | range | total |
|---|---|---|---|---|
| biology article packs (~70 MB, ~4,960 articles) | 14 | 70 s | 35–176 s | 17.2 min |
| computer science article packs (~45 MB, ~3,100 articles) | 2 | 132 s | 122–141 s | 4.4 min |
| maths article packs (~60 MB, ~4,890 articles) | 6 | 68 s | 63–114 s | 7.7 min |
| physics article packs (~65 MB, ~4,590 articles) | 4 | 105 s | 74–201 s | 8.1 min |
| image volumes (up to 1 GiB, up to ~17,000 images) | 14 | 52 s | 11–98 s | 12.0 min |

For comparison, the 2026-12-11 trace of one v1 biology pack (`enwiki-biology-006`: 251 MB, about 500 articles) took about 15 minutes. About 10 of those minutes went on filing images into the flat shared directory.

## Result in the app

The pack list shows all 40 packs. Each shows:
- "Verified publisher. Signed by the official publisher, and every file matches that signature";
- version 1;
- no missing-file or missing-volume warning.

| | count |
|---|---|
| articles, in 26 article packs | 123,532 |
| images, in 14 volumes | 188,182 |
| space on the card | 13 GB |

- **Search:** one query over the whole library. "photosynthesis" found 20 results from several packs in 2,382 ms on the first (cold) search; "black hole" found 20 in 1,300 ms. These are the app's own log lines.
- **Article:** "Photosynthesis" opened from its pack, with its figure drawn from an image volume.

## Not yet measured

- **The full library:** chemistry and earth and space, once built and converted.
- **Start-up:** time to the first searchable start after a cold launch.
- **Latency:** article-open and image latency.
- **Pack list:** time to list the packs.
- **Library move:** a move between internal storage and the card.
- **Warm search:** 1.3 s, slower than this 40-pack library should need. The search path is worth profiling on the phone.
