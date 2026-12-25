# Android: "Update all" (2026-12-24)

Settings › Wikipedia & Offline Data. With two or more official pack updates,
the updates card's key action is **Update all**, with **Show updates** beside
it. With one update nothing changes: the card shows the updates and the pack is
updated from its row, as before.

Nothing here has been seen on a phone or an emulator, and no real batch has
been downloaded.

## One review for the batch

Before anything starts, the usual gates apply once, as for a single download:
the GitHub privacy disclosure, Work offline, a connection, and "Download over
mobile data". They are asked again when the review is confirmed, then before
each pack, and every half second while a pack downloads.

The review lists the number of packs; the download still to do (at most); an
estimate of the extra space needed and the space free; a warning if it may not
fit; a note if it will use mobile data; the publisher and pack list date; and
each pack with its old and new version and size. Nothing starts until
"Update N packs" is chosen. It is disabled when not even the smallest pack fits.

### Compared with a review per pack

| Per-pack review (today) | Batch review |
| --- | --- |
| Shown after the download, once Rust has verified the publisher's signature | Shown before the download. The signature is still verified per pack, before its content is read |
| Trust badge | The publisher named once. During the run a pack is installed only if Rust reports a verified publisher |
| Pack ID and version | Title, old and new version; the run refuses any other version than the one shown |
| Article or image count | Not shown: the pack list does not carry it |
| Licence sentence | Not shown: the pack list does not carry licences. During the run each new article pack's text licence is compared with the installed pack's; a different or unreadable one is not installed and is named in the summary |
| Size of that pack | Size per pack and in total |
| "This restores a missing or damaged copy" | Not shown |
| Confirm or cancel each pack | Confirm or cancel all of them |

The publisher's signing key is not shown by either review and is not compared.
The Rust library offers updates only for installed packs from the catalog's
verified publisher, so no difference of publisher or trust can be listed in
advance. A pack whose installed copy did not match would be left out by name.

Image volumes a pack needs are approved on their signature, publisher and
project, as part of the pack. Volumes two packs share are counted twice in the
total, which is therefore a maximum.

A pack refused at the licence or trust check has already been downloaded, and
Rust deletes the file; updating it on its own downloads it again.

### The space estimate

Extra space = what is still to download + 256 MiB + 32 MiB per pack for the
search index. It ignores that each old version is removed once its replacement
is in place. Each pack is also checked before it starts, and needs its own size
plus 1 GiB free.

**2026-12-25.** The index part replaces 64 MiB per pack, which dated from when
merging waited for the end of a batch. The store now merges in bounded steps
during it
([REM_021_6_BOUNDED_BATCH_MERGE_2026-12-24.md](REM_021_6_BOUNDED_BATCH_MERGE_2026-12-24.md),
ADR 0014). Measured there, on a PC only:

| 49 article packs | Database and log, peak above the start | Above the end size |
| --- | --- | --- |
| Update, version 2 to 3 | 858 MB (17.5 MB a pack) | 746 MB |
| Fresh import into an empty library | 1,264 MB (its whole size) | 38 MB |

| Packs | New allowance | Old allowance |
| --- | --- | --- |
| 2 | 320 MiB | 128 MiB |
| 10 | 576 MiB | 640 MiB |
| 49 | 1,824 MiB (2.2 times the measured 858 MB) | 3,136 MiB |

The fixed 256 MiB is for what does not shrink with the batch (the log, a merge
under way). **Unmeasured:** the phone, exFAT, a nearly full card, and a batch
of a few packs over a large library.

## Running

It runs in the folder import's machinery (`FolderImportRun`): the same
foreground worker and notification, the same saved record, so it goes on in
other apps, survives the activity being recreated, and is run again after the
app is killed or the phone restarts. It only ever installs the versions that
were approved. While it runs, imports, downloads, removal and rebuild are
disabled, as during a folder import.

| State | Shown |
| --- | --- |
| Running | "Updating 7 of 49", the pack's title, a bar, "x of y downloaded for this pack", "Stop after this pack". Only the "7 of 49" line is announced |
| Stop pressed | The current pack finishes. The rest are dropped, as a stopped folder import is; packs that failed stay retryable |
| A pack fails (network, verification) | The rest continue. Summary "46 updated, 3 failed" with each reason, and "Retry 3 failed" |
| Licence, trust or version differs from what was approved | Not installed, named in the summary; not retried (review it on its own) |
| Not on an allowed network, no connection, or Work offline | Paused, including a download under way (what arrived is kept). "Resume N updates" |
| Three network failures in a row | Paused |
| Not enough space, or a storage error | Paused. (The folder import instead fails that file and carries on) |
| Card removed | Tried again later, as a folder import is |

A paused or failed update is kept until it is resumed or "Forget this update"
is chosen. It does not resume by itself when Wi-Fi returns. The installed
version of any pack that was not updated stays usable.

While a folder import is unfinished, Update all is disabled: both use the same
saved record, and starting it would drop the import.

## Tests

JVM: `UpdateAllPlanTest` (what is included, totals, space, left-out packs,
licence wording), `UpdateAllRunTest` (order and progress, one merge at the end,
failure and retry, Stop, pauses, refusals, a run cut off and resumed, an owed
folder import), `a11y/UpdateAllUiTest` (the card's buttons, the review's order
and confirmation, running, retry and resume).

Not tested: anything on a device or emulator; the real Rust download inside a
batch (the run is tested against a stand-in); the notification; the permission
question; TalkBack. No instrumented test was added: CI has no signed catalog
with updates to drive the flow.

The licence comparison depends on the wording of two Rust notices
(`pack_license_notice` and `text_license_notice`). If that wording changes,
packs are refused rather than installed unchecked.
