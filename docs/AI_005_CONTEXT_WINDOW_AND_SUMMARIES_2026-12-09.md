# AI-005: fitting chat to the model's context window, and chat summaries (2026-12-09)

## The gap

- **On-device models** (Qwen3.5 0.8B and 2B) run with a 4096-token window. History was trimmed only by bytes (64 KiB, at most 8 earlier exchanges). A long chat therefore overflowed the window. The runtime then refused the request with `Rejected`, and the app showed "The model refused the request or stopped before finishing an answer". That was misleading, and the chat stayed stuck.
- **Local servers** (Ollama, llama.cpp, LM Studio): the app sends no window size, and an Ollama model loads with its default window (commonly 4096 tokens). A longer prompt is cut by the server from its start, so the instructions and the oldest turns were silently lost.
- **Long chats:** there was no way to keep a long chat going short of starting a new one.

## The change

### Fitting to the window

- `LlmProvider` gained `context_window(model)` and `count_prompt_tokens(request)`; both default to `None`.
  - The on-device model reports its window and counts prompts exactly with its own tokenizer. The count uses the same tokens the runtime refuses at.
  - Local servers report `LOCAL_SERVER_CONTEXT_TOKENS` (4096). Their OpenAI-compatible API does not report the real window, so the usual default is assumed. Their prompts are estimated cautiously at one token per three bytes plus formatting.
  - Hosted providers report no window and keep the existing byte limits.
- `rag::fit_context_window` runs when a preview is prepared, through `ArticleDestination::context_window`.
  - It keeps room for the answer: the lesser of the output cap and a quarter of the window.
  - It moves the oldest earlier exchanges that don't fit out of the history, and those are summarised instead.
  - It never drops evidence or the question. If they alone leave too little room, the result is the new `ChatError::ConversationTooLong`. The app then says "The question and the article passages it needs fill this model's memory for a conversation, so nothing was sent…".

### Summaries (automatic)

- **What is stored:** schema v6 adds `chat_threads.summary` and `summary_through`. These hold a model-written summary of a thread's exchanges, up to and including one of its answers.
  - Deleting a thread or clearing personal data removes the summary with it.
  - Opening a database checks that the two columns are set together, the summary is 1–4096 bytes with no NUL, and the message is an answer of the same thread.
  - A summary can only move forward, and a stale privacy generation writes nothing.
- **What a follow-up sends:** the summary, then the exchanges after it (at most 8). The summary goes as one user message marked "context only, not evidence", answered by "Understood.", ahead of the earlier exchanges.
- **When exchanges don't fit:** the preview records how many will be summarised (`summariseTurns()`) and keeps room for a summary of up to 300 tokens.
- **On Send, before answering,** the same model and destination get one extra request (`rag::summarise_conversation`):
  - It contains the earlier summary and those exchanges, with citation markers removed.
  - It asks for at most 120 words of plain prose, with an output cap of 300 tokens.
  - Answers are cut, not questions, if that request would not fit the window.
  - The reply is kept to 4000 bytes, saved with the thread, and the question is then answered with it in place of those exchanges.
- **Consent:** that extra request goes only to the destination the user approved. The disclosure says so: "First, the model will summarise the N oldest earlier exchanges of this chat… The summary is saved with the chat and sent in their place."
- **The answer step still binds consent:** after the summary is written, the question is prepared again. It must match the disclosed preview except for the new summary, with nothing further left out. The saved thread must hold exactly that summary and those exchanges.

### Summaries (manual)

- When a saved chat has two or more exchanges, the chat sheet shows **Summarise earlier chat**.
  - It marks the next question to summarise every earlier exchange except the newest (`compact_history`, on all three chat requests, default false).
  - "Undo" clears the mark, and it clears itself after the answer.
- The chat on screen keeps every exchange; only what is sent to the model changes.

## Tests

- **wiki-store:** `chat_summaries_stay_in_their_thread_move_forward_and_are_validated` covers:
  - only an answer of the same thread and revision is accepted;
  - empty, NUL-containing and too-long summaries are refused;
  - no moving back;
  - a stale generation writes nothing;
  - corrupted columns are refused when opened.

  The migration tests now downgrade through the v6 columns.
- **wiki-ai:**
  - `oldest_turns_that_do_not_fit_the_window_are_planned_for_a_summary` covers:
    - nothing is summarised when there is room;
    - in a tight window, the two oldest of four are summarised and the newest two kept;
    - a planned summary cannot be answered before it is written, and nothing is sent;
    - with `compact_history`, only the newest exchange is kept;
    - too small a window gives `ConversationTooLong`.
  - `a_stored_summary_is_sent_before_the_remaining_turns`: the message order and the "not evidence" label; invalid summaries are refused.
  - `earlier_turns_are_summarised_by_the_model_and_cut_to_fit_its_window`:
    - citation markers are removed;
    - only the summarised exchanges are sent;
    - answers are cut to fit a small window while every question stays;
    - a far too long reply is cut to the stored limit.
- **wiki-local-model:** `the_model_reports_its_window_and_counts_prompts_with_its_own_tokenizer`, using the bundled test model.
- **wiki-ffi:** `earlier_exchanges_that_overflow_a_local_window_are_summarised_saved_and_resent`, against a fake Ollama. A saved thread of six long exchanges:
  - The preview plans some for a summary and keeps the newest.
  - Send makes exactly two requests: the summary request, with only the oldest exchanges, then the answer, with the summary in their place.
  - The summary is saved.
  - The next question sends it with nothing more to summarise.
  - "Summarise earlier chat" keeps only the newest exchange.

## Not covered

- The real window of an Ollama model is not read. 4096 is assumed, which is safe for models loaded with the default and wastes room for models configured larger.
- The quality of summaries from the 0.8B and 2B on-device models has not been judged on the phone.
- During the summary request, the progress line still reads "Reading the passages".
- No device test drives the new button. The 81 instrumented tests were re-run on the emulator for the changed bridge.

## CI

**`8439ff81`:** all nine workflows passed:
- [Rust workspace 48295313886](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48295313886);
- [Android FFI bridge 48295313932](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48295313932);
- [Android install smoke 48295314021](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48295314021);
- [Platform shells 48295313895](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48295313895);
- [Desktop Windows and macOS 48295313799](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48295313799);
- [Desktop launch smoke 48295314081](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48295314081);
- [Android Rust ABI qualification 48295313943](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48295313943);
- [Android record codec probe 48295314004](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48295314004);
- [Pack inputs on Windows and macOS 48295313826](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48295313826).
