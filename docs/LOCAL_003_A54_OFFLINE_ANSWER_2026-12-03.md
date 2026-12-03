# LOCAL-003 — grounded offline answers on the owner's Galaxy A54 (2026-12-03)

The earlier LOCAL-003 runs were on an emulator because the A54 was unavailable. The owner connected it. Code: `9fe1e618`.

**Device:** Samsung Galaxy A54 (SM-A546E), 8 cores reporting `asimddp`, about 5.6 GB of memory. The app's library, including the 0.8B Q4_0 model (563 MB, `qwen3.5-0.8b-q4_0`), lives on its 64 GB exFAT microSD card (MOBPACK-004).

## Seen on the A54

- **Native library:** at launch the app logged `native library: wiki_ffi_dotprod`: the llama.cpp build with dot-product kernels was chosen because every CPU reports `asimddp`.
- **Accept, in airplane mode:** the owner approved switching it on and off.
  - With airplane mode on (no active network; `ping` "Network is unreachable"), the chat sheet on the simplewiki Tide article (pack `simplewiki-sample-images`, read from the card) said "Model qwen3.5-0.8b-q4_0 on this phone. Nothing is sent over the network."
  - "What is a spring tide?" was answered in **26 s**, with citations "[1] Introduction" and "[2] Introduction". The answer quotes the article: "At New Moon and Full Moon, tides are higher because the Sun's tidal force adds to the Moon's".
  - Afterwards airplane mode was switched off. Wi-Fi, Bluetooth and mobile data were left as they had been (Wi-Fi and Bluetooth off, mobile data on), and the network was confirmed back.
- **Answer times:** on the RAG-003 corpus with the same app pipeline, cited answers took 16–69 s (first 10 questions: 9 cited, 1 with no matching passage).

## What was wrong, and fixed

1. **The moved model was not used.**
   - After the library moved to the card, Settings showed the model as "Changed since it was checked: verify or remove it". Chat therefore offered the owner's LAN server profile instead, and failed with "Nothing answered at that address".
   - The cause: the model's `.verified` record holds its modification time to the nanosecond. The move copies files with new times, and on the card the time is rounded a moment after writing (MOBPACK-004).
   - The fix: the record now compares digest and size always, and the modification time only where file times are reliable (`filesystem::timestamps_unreliable`). The move had already checked every file's SHA-256.
   - On the A54 the model then showed "Installed · used for chat" with no re-check.
2. **An explained abstention was reported as a fault.**
   - "Why are there two high tides each day?" was rejected three times in a row (26–32 s each) with "The answer's citations did not match this article".
   - To see why, the evaluation example (`local_answer_eval`) gained `--pack <snapshot> --article <title> --question <text>`. It reads an installed snapshot through the store's verified reader, as the apps do, and now applies the apps' display step (`answer_navigation_parts`) too.
   - Cross-compiled with the dot-product build and run on the A54, it showed the model writing "there is insufficient information to answer… [3] … [NO_EVIDENCE]": an abstention that quoted a passage on the way.
   - The rule had refused cited text containing `[NO_EVIDENCE]` as self-contradictory. Now a declared `[NO_EVIDENCE]` is an abstention whatever it cites, and its text is still never shown.
   - In the app, offline, the same question now gives "The article passages do not answer this question." (24 s).

## Failure handling

- **Earlier work:** the 2026-12-01 work handled no model chosen, a missing or changed file, an unqualified phone, low memory, severe thermal status, load failures and a 5-minute timeout, with no fallback to another model.
- **On the A54:** a changed file was reported as needing a check. A citation failure and an abstention are now told apart.
- **Fallback:** the chat sheet always names the model it will use and where it runs. It used the owner's configured LAN profile only while the on-device model was unavailable, and said so. Nothing went to a remote service.

## Tests

- `an_explained_abstention_is_an_abstention_and_its_text_is_not_shown` now includes the cited abstention, and one with a label that matches no passage.
- `a_record_matches_on_digest_and_size_and_on_time_only_where_reliable`.
- **Totals:** 1,577 Rust workspace tests and 68 desktop tests pass; fixture provenance is verified.

## CI

`9fe1e618`: [Rust workspace 47093105274](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47093105274), [Platform shells 47093105640](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47093105640), [Android FFI bridge 47093134018](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47093134018) (`OK (69 tests)`), [Android Rust ABI qualification 47093106090](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47093106090), [Android record codec probe 47093105519](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47093105519), [Desktop Windows and macOS 47093105532](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47093105532), [Desktop launch smoke 47093105461](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47093105461) and [Pack inputs on Windows and macOS 47093133496](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47093133496) passed.

## The RAG-003 corpus on the A54

`local_answer_eval` ran on the A54 itself: cross-compiled with the dot-product llama.cpp build, using the model file from the card, hybrid retrieval with the bundled embedding model, and the apps' passage limit, word budget, compact prompt, citation validation and display step. It covered all 100 RAG-003 questions.

- **Outcomes:** 61 cited answers, 40 of them citing a passage labelled relevant; 29 abstentions; 9 questions with no matching passage; 1 rejected (an uncited answer, `UnsupportedAnswer`).
- **Times for cited answers:** median 26.1 s (9.0–67.3 s). The phone's thermal status stayed normal.
- **Comparison with the desktop CPU run (2026-12-01):** that run had 82 cited answers and 9 refusals. Part of the difference is the new abstention rule: answers that quote a passage and then declare `[NO_EVIDENCE]` were refusals before and are abstentions now.
- **Not judged:** whether the answers are correct and supported. Outputs are model text and are kept out of git.

## Not yet

- **Whether the cited answers are correct** remains the owner's RAG-003 review.
- **Markdown in answers:** the model's markdown (`**bold**`) is shown literally.
