# REM-015.5: AI consent, locality, drafts, history and citations (2026-12-22)

Scope: the article chat of both apps, checked against the code and by host
tests with loopback fake model servers. No test used the Internet, a hosted
provider or an API key. No checklist box is ticked by this document.

## Behaviours and tests

"Existing" tests predate this work. Commits: **T** `test(rem-015)` consent,
drafts, history and summary fence (`dc61aeb8`); **F** the summary fence fix
(`67d2cbf2`); **D** the full-text review, the desktop gate and the app tests
(`ecd527c1`); **G** the toggle and on-device failure tests of 2026-12-23
(`6678fda3`, see the last section).

| Behaviour | Shared Rust | Android | Desktop | Status |
|---|---|---|---|---|
| 1. The review shows what will be sent; nothing goes without Send | existing `a_preview_discloses_passages_host_and_model_and_needs_consent`, `consent_does_not_transfer_to_another_destination_or_credential`; T `nothing_is_sent_to_a_model_server_without_consent`, `a_hosted_question_without_consent_opens_no_connection`; F `turns_to_summarise` in `earlier_exchanges_that_overflow_a_local_window_are_summarised_saved_and_resent` | D `SentTextTest`; G instrumented `theReviewMarksACutPassageAndShowsEverythingSentInFull`; existing instrumented `aPreviewDisclosesPassagesAndDestinationAndNeedsConsent` | D `packChat.test.mjs` (earlier conversation, full text); G "the full-text toggle holds everything a cut review leaves out"; existing `privacyClaims.test.mjs` (only Send transmits) | Fixed; host tests pass |
| 2. No fallback to a hosted provider | existing `a_local_only_provider_never_contacts_a_hosted_provider`, `missing_evidence_blocks_dispatch_and_hosted_fallback`, `chat_says_why_the_on_device_model_cannot_answer`; G `a_failed_on_device_model_never_falls_back_to_a_hosted_provider` | existing instrumented `aFailedLocalModelNeverFallsBackToAConfiguredHostedProvider` | existing `providers_are_explicit_and_hosted_ones_need_a_model` (one explicit destination per request) | Covered; the on-device case on the host only |
| 3. No telemetry or other AI traffic | existing outbound-policy tests (`outbound_policy.rs`); connection counter in `local_only_traffic.rs` | D `NoTelemetryTest` (classpath and `Cargo.lock`) | existing `privacyClaims.test.mjs` (dependencies, `Cargo.lock`, CSP); D `work_offline_refuses_to_read_a_network_servers_model_list` | Fixed (desktop); static and host evidence only |
| 4. A draft that fails validation is not shown or saved | existing `invented_and_old_revision_citations_are_rejected`, `no_claims_or_unclosed_claims_cannot_be_displayed_as_grounded`; T `a_draft_with_a_foreign_citation_is_neither_shown_nor_saved` | existing instrumented `aDraftWhoseCitationsFailTheCheckIsRemoved`, `stoppingAStreamingAnswerDiscardsItsDraft` | D source check in `packChat.test.mjs` (draft cleared, one path adds an answer) | Covered |
| 5. Saved history stays local and is what was shown | existing `saved_answer_is_atomic_revision_scoped_and_never_retrusted_on_replay`; T `saved_history_holds_the_question_and_answer_that_were_shown`, `a_summary_is_not_requested_after_history_was_cleared_disabled_or_deleted` | existing instrumented `chatHistoryIsPrivateAndRefusesForeignThreads`, `ManifestBackupTest` (not backed up) | existing `desktop_chat_history_reads_are_revision_scoped_and_privacy_fenced`, "saved answers never show raw citation IDs" | Fixed; host tests pass |
| 6. A citation opens exactly the cited passage | existing `a_citation_opens_its_exact_revision_with_the_passage_highlighted`, `exact_retrieved_revision_can_be_cited` | existing instrumented `ChatCitationUiTest` | D "a citation opens only the cited page at the cited revision" | Covered |

The instrumented Android tests named above run in the emulator job of the
"Android FFI bridge" workflow; none was run on a device or locally. The desktop checks of React components read
source text, because the Node tests have no DOM.

## Defects found and fixed

1. **Earlier exchanges could be sent after they were deleted.** When a reviewed
   request first had to summarise earlier exchanges, they were sent to the
   model before the privacy generation was checked. Clearing chats, turning
   history off or deleting the thread between Review and Send did not stop
   that request; only saving the summary was refused. The test recorded the
   request carrying the cleared questions. Now nothing is sent and the request
   fails with "review the request again" (F).
2. **The desktop review left out the earlier conversation.** A follow-up sends
   earlier questions and answers, the saved summary and, sometimes, a
   summarisation request; the desktop review mentioned none of them (D).
3. **Both reviews cut each passage at 280 characters without saying so.** The
   whole passage is sent. Cuts are now marked and "Show the full text that is
   sent" lists the whole passages, summary and earlier exchanges. Android had
   shown only the number of earlier exchanges (D).
4. **Desktop Work offline could still read a LAN server's model list.** The
   chat panel reads the model choices once; if the active profile changed
   afterwards, preparing a question contacted a server on the local network
   while Work offline was on. No question or article text was sent. The native
   side now applies the switch (D).

## Still open

- **Live traffic evidence with real providers.** It needs the owner's API keys
  and was not attempted. It also includes capturing traffic from the installed
  apps during a local-only and an on-device session.
- **On a device:** the instrumented tests run on CI's x86_64 emulator (the
  "Android FFI bridge" job), not on a phone. The changed review card was seen
  on the phone (below) but not in the desktop window.
- **On-device failure in the Android app** has no instrumented test: the app
  offers an on-device model only after a pinned catalog file (hundreds of MB)
  is installed, which no test downloads.
- **Owner decision:** on Android, Work offline does not stop AI chat with a
  LAN or hosted model; on the desktop it does. Android's switch text speaks of
  the reader, and the Privacy & Network page says what chat sends.
- The fixed instructions to the model, and the article's project and page ID,
  are sent but not listed in the review.
- The desktop chat panel does not reload its model choices after Settings; the
  review shows the destination actually used.

## CI

Exact head `4e787433b168c860deeb5e915b79c7b8e1f151a8`, all eight workflows passed: Rust workspace 51037538567, Android FFI bridge 51037538936, Android Rust ABI qualification 51037538632, Android install smoke 51037538852, Desktop launch smoke 51037538843, Desktop Windows and macOS 51037538797, Pack inputs on Windows and macOS 51037538698, Platform shells 51037538828. The instrumented Android tests are part of "Android FFI bridge", which runs the whole suite on an emulator and requires its exact count (`OK (90 tests)` on this head). An earlier version of this paragraph said that no Android UI workflow had run; that was wrong.

## On the A54 (2026-12-22)

The side-by-side test app (`org.foundationlibrary.reader.remtest`, a debug build of `8cd977f0`, its own library with one CS pack; the real app was not touched) was pointed at a fake OpenAI-compatible model server run on the development computer for this check (`127.0.0.1:11435`, reached from the phone through `adb reverse`; it listed one model and logged every request). No hosted provider, no API key and no Internet were used.

- **Settings › AI Assistant › Find models** asked only `GET /api/tags`, as its note says.
- Asking "What does this algorithm find?" on *Reeds–Sloane algorithm* and pressing **Review request** opened the review: "This will be sent to http://127.0.0.1:11435, a server on this device (model fake-model:1b)", the question, "1 passage from “Reeds–Sloane algorithm”, revision 1379968995" and the passage, cut with "…". Nothing was sent while the review was open (the server's log held only the model-list reads).
- **Show the full text that is sent** showed the whole passage and changed to **Hide the full text**.
- After **Send**, the one request (`POST /v1/chat/completions`, model `fake-model:1b`) carried exactly the reviewed question and the passage in full, plus the fixed instructions and the project, page ID and revision (already listed above as sent but not shown in the review).
- The fake server's reply was not in the format the app expects; the app said "The provider sent an unexpected response." and showed no answer.

**Finding:** the review opens inside the half-height chat sheet, so the destination, question and passages sit in a scroll area about 120 px tall and only "Show the full text that is sent" is visible until the sheet is dragged up. Passed to the Android accessibility work (REM-016.3) to raise the sheet to full height when the review opens, as "About this chat" already does.

Screenshots were kept outside the repository (development computer scratch).

## Two test gaps closed (2026-12-23)

**Full-text toggle, on screen.** `ChatReviewFullTextUiTest` turns history on,
installs a new synthetic pack whose one passage is longer than 280 characters
(`fixtures/synthetic/wpack/android-long-passage.wpack`) and asks a fake model
server on the device. In the review it checks that the passage is cut and
marked, that "Show the full text that is sent" shows the whole passage, the
exchange to be summarised and the one sent with the question, and that "Hide
the full text" removes them. A later review shows the saved summary. The CI
emulator job now requires `OK (95 tests)`. The test was compiled locally, not
run; the same four requests were replayed through the shared library on the
host, with the passages and history the test expects. The desktop toggle is a
native `<details>` element; its test reads the component's source.

**On-device failure with a hosted provider set up.** The Rust test prepares a
hosted question with a fake key, then fails an on-device request twice: with
the runtime failing as it starts (injected by a test-only switch) and with the
real llama.cpp runtime past its time limit (the small test model). The errors
are `OnDeviceFailed` and `Timeout`, and the process's hosted connection counter
does not move. The hosted transport goes only to the provider's fixed host, so
the test counts started connections with that counter rather than at a fake
server. It was checked to fail when an on-device failure is reported as a
network one. No app defect was found.
