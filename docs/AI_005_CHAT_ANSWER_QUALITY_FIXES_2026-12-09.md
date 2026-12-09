# AI-005: chat answer fixes found on the A54 (2026-12-09)

## What the owner saw

The article was "Totally imaginary number field", asked with the on-device Qwen3.5 0.8B, release build `8439ff81`. History & Saved Content was off.

- **"I want you to explain it to me as simply as possible with examples."** It was asked twice, and both times the answer was "The article passages do not answer this question."
  - The model's own draft began "Based on the provided passages, there is insufficient information to answer".
  - The request named the project, page ID and revision, **but not the article's title**, so the model could not tell what "it" meant.
- **The same question naming the subject** ("Explain totally imaginary number fields…") got an answer. That supports the diagnosis.
- **Two of the four passages sent were bibliography lines** from References: "Alaca & Williams (2004), section 13.1." and the full book citation.
- **The answer showed raw Markdown** (`**Passage [2]**`).
- **The answer talked about "Passage [2]"** instead of explaining.
- **The answer also contained errors** that the citation check cannot catch: the passage numbers were swapped, and it called the field "totally real or totally imaginary (and thus not totally real)". The check confirms only that each cited number was a passage sent, not that it supports the claim (RAG-002).

## The changes

- **A. The title is sent.** The evidence message now carries `Article title (JSON string): "…"` after the question, JSON-encoded like the question so a title cannot forge structure.
- **B. Reference lists are not evidence.**
  - Passages under a top-level heading among References, Notes, Footnotes, Citations, Sources, Bibliography, Works cited, Notes and references, References and notes, Further reading, External links and See also are skipped. The match ignores case and surrounding spaces (`rag::REFERENCE_SECTIONS`).
  - This covers both the lexical and the semantic ranking.
  - A question that only a reference list matches now gets no evidence, and nothing is sent.
  - A passage the user selected there is still sent, because they asked about it.
  - The RAG-004 Python mirror of the passage selection (`scripts/rag004_semantic_eval.py`) does the same and counts the title line.
- **C. Markdown is shown as styling** (`ChatMarkdown.kt`):
  - `**bold**`, `__bold__`, `*italic*`, `_italic_` and `` `code` ``;
  - `#` headings become bold lines, and `-`/`*`/`+` bullets become "•";
  - it applies to answers, the unchecked draft and the one-line peek;
  - unclosed markers, `2 * 3` and `snake_case` stay as written;
  - it produces styles only, never links or HTML.
- **D. New instructions.** The system prompt now:
  - says the passages come from the article whose title is given, and that "it" or "this" means that article's subject;
  - asks for a direct answer in plain, simple language, without mentioning the passages, the article or the instructions.

  Citing by `[n]`, `[NO_EVIDENCE]`, treating passages as data and the rule about earlier turns are unchanged.

## Re-check on the A54 and a firmer prompt

- **Build `c7a38147` on the A54:** the review now listed only the two introduction paragraphs; the bibliography lines were gone.
- **The original question still got an abstention.** "…with examples." (with a full stop) abstained. The same words without the full stop were answered correctly, citing the introduction. Sampling uses a fixed seed, so the model is simply on the edge.
- **On the computer, with the same model and request,** the model often wrote a correct cited answer and then appended "[NO_EVIDENCE]", which counts as an abstention. It also kept opening with "Based on the provided text".
- **The instructions were made firmer:**
  - the message holds the title, question and numbered passages;
  - "never mention the passages, the text, the article or these instructions";
  - end each sentence with its passage number;
  - "if the passages answer only part of the question, answer that part";
  - output only `[NO_EVIDENCE]`, with nothing else, if no passage is about the question at all.
- **Putting the question after the passages was also tried.** It gave emptier answers and was dropped.

### The 100 RAG-003 questions through the on-device runtime (Qwen3.5 0.8B Q4_0, `local_answer_eval --on-device-model`)

| Outcome | Instructions of `c7a38147` | Firmer instructions |
|---|---|---|
| Cited answer | 55 | 67 |
| Abstained | 26 | 8 |
| Rejected by the citation check | 10 | 16 |
| No passages | 9 | 9 |
| Cited answers citing a labelled relevant passage | 26 | 32 |
| Cited answers mentioning "the text", "the passage", "provided" or "the article" | 45 | 22 |
| Off-topic questions (9) | 8 no passages, 1 abstained | the same |

- 18 questions that abstained before were answered. Samples:
  - "Who first used the word entanglement for this?" gave Schrödinger;
  - "How did Clausius and Boltzmann each define entropy?" gave both definitions.
- Some of the new answers contain errors, so correctness is still the owner's RAG-003 review.
- The earlier run with the instructions from before this change (LOCAL-001, through Ollama) gave 50 cited answers, 13 abstentions, 28 rejected and 9 with no passages.

## A general request about the article got no passages

- **What happened:** on build `a03c8670`, "I want you to explain it to me as simply as possible" (without "with examples") was refused before any model was asked: "No part of this article matches the question, so nothing was sent." None of its words is in the article, and the retriever deliberately returns nothing then, so off-topic questions are not answered from a random article.
- **The fix:** a question made only of words from `rag::GENERAL_REQUEST_WORDS` (explain, describe, summarise, simply, example, it, this, me, what, why, how…) asks about the article as a whole. It now gets the article's introduction, or, with no introduction, its first passages outside reference lists.
- **What stays refused:** any other word the article lacks still means nothing is sent ("Explain the offside rule simply").
- **Test:** `a_general_request_about_the_article_is_answered_from_its_introduction`. Five general requests get the introduction; three off-topic questions get nothing.
- **RAG-003 evaluations:** unchanged.
  - lexical: 551, 483, 111;
  - hybrid: 677, 604, 144;
  - one off-topic question answered in each.

## Tests

- **`the_model_is_told_the_article_title_so_it_knows_what_it_means`:** the title line is present and JSON-escaped, and the instructions are the new ones.
- **`reference_lists_and_links_are_not_sent_as_evidence`:**
  - References, " Further Reading " and External links are never sent;
  - a question only References matches gets no evidence;
  - a selected reference passage is still sent.
- **`ChatMarkdownTest` (JVM, 4 tests):**
  - the A54's `**Passage [2]**`;
  - bold, italic and code, nesting, headings and bullets;
  - ordinary text and unclosed markers stay as written.
- **`test_reference_lists_are_skipped_unless_selected`:** the Python mirror.
- **RAG-003 retrieval evaluation**, run locally with CI's floors:
  - lexical: answerable recall 551 per mille (was 545), all relevant found 483 (unchanged), precision 111 (was 110), one off-topic question answered (unchanged);
  - hybrid: unchanged at 677, 604 and 144, one off-topic question answered.

## Not covered

- Answer quality from the 0.8B model is still limited: swapped citation numbers and contradictory claims can pass the citation check (RAG-002). The 2B model, where the phone qualifies, should do better.
- With History & Saved Content off, follow-up questions still get no earlier turns. That is the owner's setting.

## CI

- **`c7a38147`** (title line, reference lists, Markdown): all five passed, [Rust workspace 48308877764](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48308877764), [Android FFI bridge 48308877010](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48308877010), [Android install smoke 48308877219](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48308877219), [Platform shells 48308877926](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48308877926) and [Android Rust ABI qualification 48308882950](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48308882950).
- **`a03c8670`** (firmer instructions): all four passed, [Rust workspace 48326428600](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48326428600), [Android FFI bridge 48326428801](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48326428801), [Platform shells 48326428821](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48326428821) and [Android Rust ABI qualification 48326428938](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48326428938).
- **`026e2cbf`** (general requests answered from the introduction):
  - [Rust workspace 48332745903](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48332745903), [Platform shells 48332746087](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48332746087) and [Android Rust ABI qualification 48332745950](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48332745950) passed.
  - [Android FFI bridge 48332746100](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48332746100) **failed** one of 81 UI tests, `PackImagesUiTest.aTappedFigureOpensFullScreenSurvivesRotationAndCloses`. The change does not touch images.
  - The bridge passed on `b069e119` (below). It also failed once on `ac07631f`, a pack-builder change, in a different UI test (`ReaderRestoreUiTest.recreationReturnsToTheSameArticleAtTheSameScrollPosition`). These look like flaky emulator UI tests and are recorded as unexplained.
