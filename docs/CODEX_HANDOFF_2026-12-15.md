# Handoff to Codex — 2026-12-15

Written by Claude Code at the owner's request. Continue the remediation work from here.

## Read first

1. `CLAUDE.md` — layout, verification commands, commit rules.
2. `docs/WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md` and `docs/WIKIPEDIA_AI_READER_REMEDIATION_TODO.md` — the active plan.
3. `docs/WIKIPEDIA_AI_READER_TODO.md` — canonical checklist; don't edit casually.
4. `docs/REM_002_*` to `docs/REM_006_*` — evidence for the most recent work, including each item's gaps.

## State

- Branch `master`; last code change `9e5695d8` (REM-006), with all nine exact-head CI workflows passing. Later commits are docs only.
- The A54 runs a signed release build of that code (installed 2026-12-15). The owner's library upgraded from schema 1 to 4: `quick_check` ok, `foreign_key_check` clean, 33 article packs and 16 image volumes all `ready`, 155,145 search entries, search format 1.

## Done recently

| Item | Code | Ticked | Still open |
| --- | --- | --- | --- |
| REM-002 v2 artifacts from normal builds | see evidence doc | .1–.4 | .5 (partly observed on device, below) |
| REM-003 trust re-verified on open | `886e4729` | .1 .2 .4 | .3 UI/device |
| REM-004 replacement families and authority | `874a65f7` | .1–.4 | .5 device folder-import cases |
| REM-005 restore missing/damaged packs | `15a82ff8`, `7c77948a` | .1 .2 | .3 UI/device, .4 (incl. disk full) |
| REM-006 search index detection and rebuild | `9e5695d8` | .1–.3 | .4 (bug below), .5 disk full |

Parent boxes are the owner's to tick. No boxes were ticked from the 2026-12-15 device run.

## Device observations, 2026-12-15 (A54, Android 16, code at `9e5695d8`)

Manual run via adb in a side-by-side debug app (`org.foundationlibrary.reader.remtest`). Test data: a copy of job `enwiki-earthspace-050` converted with `wiki-pack job run` (456 articles, 216 images, custom/unsigned).

- **REM-002:** folder import installed the article pack and its image volume, labelled "Custom — integrity verified". After a restart, search found "100% renewable energy" and it rendered offline with its infobox image. Not done: GUI-service vs CLI comparison, desktop, corrupt-volume and incomplete-job cases.
- **REM-005:** deleted the installed article pack file. The pack showed "This pack's file is missing…" and search returned no results. Re-importing the same folder reported "Installed 1 pack. 1 was already installed." and search worked again. Only the folder path and a custom article pack were tried.
- **REM-006:** dropped `article_fts`. Settings showed "Search needs rebuilding / The search index is missing…"; **Rebuild search** repaired it and search returned the article. Not observed: progress text (too fast at 456 articles), cancel, the other problem states.
- **REM-003:** flipped one byte in the installed pack's header. The pack showed "Verification failed…" and was not searched. Only a custom pack was tried; official pack and key removal were not.
- **REM-004:** nothing specific run on device.

## What is left, in suggested order

1. **Bug (REM-006.4, Android): a refused search shows nothing.** With the index missing, searching in Packs mode leaves the home screen as it was. No "Search needs rebuilding…" message is visible, although `ArticleReader.kt` (~line 565) calls `onMessage(packErrorMessage(error), null)` and `packErrorMessage` maps `SearchNeedsRebuild`. Find where the message is lost, add a regression test, fix it. Check the desktop search surface for the same problem.
2. Minor: a missing custom pack shows trust status "Not yet checked. This pack has not been checked yet." above its (correct) missing-file note. Consider suppressing or rewording the trust line for missing packs.
3. Remaining device/UI coverage for REM-002.5, REM-003.3, REM-004.5, REM-005.3, REM-006.4.
4. Disk-full tests for REM-005.4 and REM-006.5.
5. Measure cold open-to-searchable time on the A54 with the real library. REM-003/REM-006 added per-open header checks and search-coverage counts; this has not been timed (`am start -W` does not include the async library open). Cache the health check if it is too slow. Feeds REM-017.
6. There is no UI for explicit custom-pack replacement (`install_replacing` exists in the library only).
7. Desktop search rebuild has no progress or cancel.
8. Then REM-007 onward, in the order the remediation TODO gives (REM-007 … REM-020).

**Pack transfers to the A54 are paused. The owner said on 2026-12-15 not to continue transferring the rest of the packs.** The series outputs are on the microSD build card under `foundation-wikipedia/series-v2-*`; leave them until the owner asks. Future official series jobs need `job create --series-input`.

## How this work has been run

- Per item: failing regression test → fix → local checks → commit and push to `master` → exact-head CI (`gh run list --commit <full 40-char SHA>`) → evidence doc `docs/REM_00N_<TOPIC>_<date>.md` → tick only the child boxes the evidence supports.
- Conventional commits, lowercase. **No `Co-Authored-By` or similar trailers**; a global commit-msg hook rejects them.
- The owner prefers the correct design over a hack; format changes and rebuilds are acceptable.

## Local environment notes

- Run tests with `umask 022`. Use `CARGO_INCREMENTAL=0` (disk is tight). The Python suite has a known local baseline of 3 failures and 26 errors; CI is authoritative for it.
- `wiki-pack` has two binaries: `cargo run -p wiki-pack --bin wiki-pack -- …`.
- Desktop backend: `cd desktop/src-tauri && cargo +1.90.0 test --locked` (no clippy or rustfmt installed for 1.90). The desktop sources are not kept in rustfmt default style: do not run rustfmt over them, it rewrites whole files. Frontend: `cd desktop && npm run lint && npm test`.
- Android: `JAVA_HOME=~/.jdks/jdk-17.0.21+9`; from `android/`, `gradle -q :app:compileDebugKotlin :app:compileDebugAndroidTestKotlin`. Regenerate UniFFI bindings after any `wiki-ffi` export change, including doc comments: `bash android/scripts/generate-uniffi-kotlin.sh`. CI greps an exact instrumented test count.
- Scratch goes in gitignored `./tmp`; large data on the microSD card under `/media/phil/0dad78de-*/foundation-wikipedia`.

## The A54 (serial `R5CW31AX4FL`)

- **Other agent sessions share it. Ask the owner before any adb use and wait until they say it is free.**
- Check the focused window and call state before UI input. Never enter or bypass the PIN. Ask before changing settings or granting permissions.
- The owner's real app is `org.foundationlibrary.reader`, with their library on the SD card. Never uninstall it, clear its storage, or install during an import. Do destructive tests in a side-by-side debug build (temporarily add `debug { applicationIdSuffix = ".remtest" }` to `android/app/build.gradle.kts`; do not commit that).
- Release build, from `android/`: `RUST_ANDROID_ABIS=arm64-v8a gradle :app:buildRustArm64`, then `FOUNDATION_ANDROID_SIGNING=~/.config/foundation-wikipedia/android-release.properties gradle :app:assembleRelease`. Verify with apksigner that the certificate SHA-256 is `4b4687ed9f1766dddffaf167b8380512589f29beeaf0cd462098808382ec8889` before `adb install -r`.

## Left in place by the last session

- On the phone: the test app `org.foundationlibrary.reader.remtest` (its one article pack is deliberately tampered) and `Download/foundation-remtest/` (the two test `.wpack` files). Usable for the remaining device checks; remove both when finished, telling the owner.
- On the microSD card: `foundation-wikipedia/a54-library-backup-2026-12-15/` — the owner's library database (`.sqlite` + `-wal`, ~900 MB) as it was before the schema 4 upgrade. Keep until the owner says it can go.
- In the repo's gitignored `tmp/a54-test/`: the converted test job and the throwaway adb UI helpers (`ui.py`, `steps.py`, `db.py`) used for the run above.

## Owner gates and safety rules

- Held for the owner: STORE-002/003 and RAG-002 stay unchecked; FUT-* deferred; AI-003 needs their live test; SRC-002 and SRC-005; TalkBack checks (MOB-003, QA-001); RAG-003 needs their review marks; TRUST-003, MOBPACK-004, LOCAL-003 and UPD-001 need decisions; PACK-005 and ARCH-001 boxes.
- Never print, copy or commit anything from `~/.config/foundation-wikipedia/` (pack signing key, Android keystore and password). Sign packs only through `wiki-pack`. Do not read `~/.config/p2ptunnel/config.toml`.
- Confirm with the owner before any GitHub release or published checksum, and remind them to back up both keys before the first public release.
- Never touch the real desktop data at `~/.local/share/org.foundationlibrary.reader`. No OS keychain writes. Never use the Wikimedia Maps service or OSM tile servers.
- Tell the owner before deleting anything on their machine.
