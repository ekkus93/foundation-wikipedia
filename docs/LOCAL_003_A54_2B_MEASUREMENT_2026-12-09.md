# LOCAL-003: Qwen3.5 2B against 0.8B on the owner's Galaxy A54 (2026-12-09)

The catalog offers Qwen3.5 2B (Q4_0) only on 8 GB-class phones. The A54 (SM-A546E) has 6 GB and reports 5.3 GiB. After the 0.8B model gave a wrong and an empty answer on the A54, the owner asked for the 2B to be measured on the A54 itself.

## Method

- **The pipeline:** `local_answer_eval` (code `026e2cbf`) was cross-compiled for `aarch64-linux-android` with the dot-product llama.cpp build the app loads (`GGML_CPU_ARM_ARCH=armv8.2-a+dotprod`) and run on the A54 from `/data/local/tmp`. It uses the apps' article-chat pipeline:
  - hybrid retrieval with the bundled embedding model;
  - the passage limit and word budget;
  - the instructions of `a03c8670`;
  - citation validation and the display step.
- **The models:** the catalog's own files, opened with the apps' runtime settings: a 4,096-token context and the fixed-seed sampler. The tool skips the phone qualification gate, so the 2B could run.
- **Measurements:** a phone-side script sampled, every second:
  - the process's peak resident memory (`VmHWM`);
  - the lowest `MemAvailable`;
  - the battery temperature.
- **Conditions:** the phone was on USB power, and only the test tool was running in the foreground. It ran detached from adb (`nohup`).

## The owner's article questions

The article is "Totally imaginary number field", from the installed pack `enwiki-maths-50`.

| Question | 0.8B | 2B |
|---|---|---|
| "I want you to explain it to me as simply as possible" | 4.7 s. Wrong: "impossible … totally imaginary and not totally real" | 20.4 s. Plain, but wrong: says *every* number field is totally real or totally imaginary (the article says this of Galois fields) |
| "What is it?" | 4.7 s. Empty: "This article explains the definition…" | 21.5 s. Correct: cannot be embedded in the real numbers, also called totally complex; the Galois fact stated correctly |
| "…as simply as possible with examples." | 8.1 s. Correct, but opens "Based on the provided text" | Correct: imaginary quadratic, cyclotomic and CM fields; the Galois fact correct |

| | 0.8B | 2B |
|---|---|---|
| Process peak memory | 1,247–1,267 MB | 2,188–2,328 MB |
| Lowest free memory (`MemAvailable`) | 1,511–1,667 MB | 681–986 MB |

## The 100 RAG-003 questions on the A54

| Outcome | 0.8B | 2B |
|---|---|---|
| Cited answer | 70 | 73 |
| …citing a passage labelled relevant | 33 | **51** |
| …mentioning "the text", "the passage", "provided" or "the article" | 22 | **8** |
| Abstained | 2 | 8 |
| Rejected: citation does not support the answer | 18 | 7 |
| Rejected: citation to a passage not sent | 1 | 0 |
| Rejected: timed out | 0 | 3 |
| No passages | 9 | 9 |
| Off-topic questions (9) | 8 no passages, 1 "answered" | 8 no passages, 1 abstained |
| Time per cited answer: median (range) | 20.0 s (9.3–104 s) | **75.8 s** (29.8–226 s) |
| Process peak memory | 1,284 MB | 2,067 MB |
| Lowest free memory | 1,256 MB | **539 MB** |
| Battery temperature | 40–41 °C | 34 °C at the start, then about 41 °C |
| Run time | 49 min | 2 h 29 min |

- **The off-topic question the 0.8B "answered":** "Who won the football World Cup in 1998?", asked about Entropy. It answered "The article explains the concept of entropy…", citing the introduction. It names no winner, but it is still a cited non-answer.
- **Answers that changed between the models:** 14 questions rejected with the 0.8B got a cited answer with the 2B; 6 went the other way. 6 of the 0.8B's cited answers became abstentions with the 2B.
- **Not judged:** whether the cited answers are correct is the owner's RAG-003 review. The outputs are model text and are kept out of git.

## Conclusion

- **The 2B gives better grounded answers on the A54:**
  - 51 cited answers point at a labelled relevant passage, against 33;
  - fewer unsupported answers;
  - far fewer answers about "the text".
- **It is slow on this phone:** a typical answer takes over a minute, the slowest almost 4 minutes, and 3 of 100 hit the time limit.
- **Memory:** with only the test tool running, free memory fell to 539 MB. In the app, with its interface and the owner's other apps, Android would have less to spare.
- **The thermal state stayed normal** at about 41 °C.

The catalog's 8 GB-class limit for the 2B is unchanged. Offering it on 6 GB phones as an opt-in, with a warning about speed and memory, is the owner's decision.
