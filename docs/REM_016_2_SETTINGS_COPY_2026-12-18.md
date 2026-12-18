# REM-016.2 — Stale Settings and development descriptions corrected (2026-12-18)

**Remediation ID / requirement:** REM-016.2 / [R-016](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md). **Exact tested code:** `ddf235156426469faf3eb1d54c39a5b8359b1516` (one commit, text only).

## What was wrong and what it says now

| Where | Was | Now | Checked against |
| --- | --- | --- | --- |
| Desktop Settings › Privacy & network (`desktop/src/SettingsPages.tsx`) | "Audio and video in articles are not played or downloaded; only their captions are shown." | Audio and video are not stored in packs. They stream from Wikimedia's media servers (which see the IP address and file) only when opened, after a one-time notice. Nothing is saved, and nothing is requested while Work offline is on. | Commons A/V links go to `startAv` and then the `av_stream` command (`desktop/src-tauri/src/lib.rs`). `OnlineReader.tsx:312` refuses while Work offline is on, disconnected or offline. The disclosure is `AV_STREAM_DISCLOSURE` in `avStream.ts`. The wording matches Android's `PrivacyNetworkSection.kt`. |
| `README.md` | "bootstrap previews, not functioning Wikipedia readers"; "nine" crates; Android "static placeholder" | development previews that read installed packs, plus online reading on the desktop when Work offline is off; AI sends nothing until the person reviews a request and chooses Send; eleven crates; UniFFI connects the core to Android | the apps' reader, pack and AI code; `ls crates` |
| `docs/DEVELOPMENT.md` | "the CLI only prints bootstrap help"; static placeholders; "no Internet permission yet" | `wiki-pack` builds, converts and inspects packs. The apps read installed packs. Android's INTERNET permission comes from the rustls-platform-verifier AAR, used only for explicit downloads, A/V and AI requests. | `tools/wiki-pack/src/main.rs`; `android/app/build.gradle.kts` |

Endpoint and context disclosures were checked and kept unchanged: the hosted AI notice, the local-server notice (LAN is not offline, HTTP only, the test sends only "Reply OK."), and the Android network disclosure list.

## Checks

- Desktop `npm run lint` and `npm test` (168) passed on master after the merge. No Rust or Kotlin changed.
- Exact-head CI on `ddf23515`, all passed: Rust workspace 50258201116, Platform shells 50258201192, Desktop Windows and macOS 50258201148, Desktop launch smoke 50258201051.

## Left for REM-016.1/.3–.5

These lines were not verified and are left as they are:
- "no Gradle wrapper" (`README.md`, `DEVELOPMENT.md`);
- "prototype shell" (`DEVELOPMENT.md:333`);
- "This preview supports HTTP only" (`AiAssistantSettings.tsx`).

Observing the running apps belongs to REM-016.1 and .3–.5.
