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
