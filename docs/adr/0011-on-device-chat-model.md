# ADR 0011 — On-device chat model and runtime for Android

**Status:** Accepted (owner, 2026-12-01)  
**Date:** 2026-11-30  
**Requirements:** LOCAL-001 (LOCAL-002, LOCAL-003 follow), SPEC §15 (downloaded, not bundled, compact Q4-class model; Qwen3.5-0.8B as the first candidate; 4K–8K context pending benchmarks)

## Context

The apps already run llama.cpp on the device for passage embeddings
(ADR 0010, `third_party/llama-cpp-sys-2`, llama.cpp `d812350`). LOCAL-001
chooses a chat model and runtime by measurement on a real phone: memory,
startup, speed, 4K–8K context, heat, battery, ABI and cancellation.

## Candidates and licences

| Model | Licence | File used | Size | Loads in the app's llama.cpp |
|---|---|---|---|---|
| Qwen3.5-0.8B Q4_0 | Apache-2.0 | ggml-org/Qwen3.5-0.8B-GGUF @ `1c0b5292`, SHA-256 `57d19977…` | 563 MB | yes |
| Qwen3.5-0.8B Q8_0 | Apache-2.0 | same repository, SHA-256 `49738991…` | 834 MB | **no** (`tensor blk.0.ssm_beta.weight not found`: converted by a newer llama.cpp) |
| Qwen3.5-2B Q4_0 | Apache-2.0 | unsloth/Qwen3.5-2B-GGUF @ `f6d5376b`, SHA-256 `cd70221b…` | 1,215 MB | yes |

A model file must therefore be pinned to one tested against the app's exact
llama.cpp version (a requirement for LOCAL-002's manifest).

## Measurements on the owner's Galaxy A54

SM-A546E, Exynos 1380 (4× Cortex-A78 + 4× A55, ARMv8.2 with dot-product),
5.3 GB RAM, Android 14+; 4 threads; on USB power.

**Throughput** (`llama-bench` built from llama.cpp `d812350`, the app's
exact source; tokens per second, empty / 4K / 8K tokens already in context):

| Build | Model | Prompt | Generation |
|---|---|---|---|
| Baseline: ARMv8-A, llamafile on (what the app ships; runs on any arm64 phone) | 0.8B Q4_0 | 44.8 / 32.1 / 28.8 | 20.1 / 12.7 / 8.7 |
| Dot-product: ARMv8.2-A+dotprod+fp16 | 0.8B Q4_0 | 130.3 / 87.1 / 63.1 | 19.7 / 15.3 / 12.4 |
| Baseline | 2B Q4_0 | 15.0 / 12.5 / – | 8.8 / 6.6 / – |
| Dot-product | 2B Q4_0 | 43.3 / 28.3 / – | 1.1 / 0.9 / – (anomalous, see below) |

**Through the app's binding** (`llama-cpp-2` with the vendored, patched
`llama-cpp-sys-2`; baseline build; prompt fed in 256-token chunks with a
stop check between chunks):

| Measure | 0.8B Q4_0 | 2B Q4_0 |
|---|---|---|
| Model load | 1.1–1.9 s | 3.2 s |
| First token after a 2,000-token prompt (4K context) | 44.5 s | 141 s |
| First token after a 6,000-token prompt (8K context) | 165 s | – |
| Generation with the prompt in context | 10.3 tok/s (4K), 7.8 (8K) | 5.5 tok/s |
| Peak memory | 703 MB (4K), 743 MB (8K) | 1,325 MB |
| Stop requested while reading the prompt | stopped after 2.3 s (one chunk) | – |
| Stop requested while generating | stopped after 9 ms | – |

- The apps' chat prompt is about 1,500–2,000 tokens (6 passages, 900 words,
  instructions). On the baseline build that is 35–45 s before the first
  word; with the dot-product kernels about 12–15 s.
- The 2B's generation collapsed to about 1 token/s on the dot-product run,
  while its prompt speed was normal. The phone was short of memory that day
  (Android's low-memory killer was reclaiming apps), so memory pressure is
  the likely cause; not confirmed.
- **Heat:** battery temperature rose from 27.4 °C to 35.5 °C over about
  40 minutes of continuous benchmarks. No thermal shutdown.
- **Battery:** not measured; the phone was on USB power throughout.
- **ABI:** arm64-v8a measured on the A54; the app's x86_64 build (emulator)
  runs the embedding model in CI but was not benchmarked for chat.

## Answer quality (RAG-003 suite, the apps' pipeline)

`crates/wiki-ai/examples/local_answer_eval.rs` puts the 100 RAG-003 questions
through the apps' own chat pipeline (hybrid retrieval, 6 passages, 900 words,
citation validation) to a model in Ollama. Ollama's library has these models
only as Q8_0, so Q4_0 may score somewhat lower. After the repeated-citation
change (RAG-002, 2026-11-30):

| Model | Cited answers | Abstained | Rejected | Cited answers that cite a labelled passage |
|---|---|---|---|---|
| Qwen3.5-0.8B | 50 | 13 | 28 | 19 of 50 |
| Qwen3.5-2B | 65 | 0 | 26 | 38 of 64 |
| Qwen3.5-9B (reference) | 80 | 2 | 9 | 60 of 80 |

(9 off-topic questions got no passages and were not sent, for every model.)
The small models' rejections are mostly passage IDs written wrongly (16 each:
truncated, or a section number changed, e.g. `…:7:1:b4` for `…:6:0:b2`) and
answers with no citation (0.8B: 11, 2B: 8). Correctness of the cited answers
is not judged here; that is the owner's RAG-003 review.

Before the repeated-citation change, rejecting a passage cited twice caused
41 of the 9B's 42 rejections and half of the 2B's; this was fixed for every
provider, not only on-device.

## Options

1. **Qwen3.5-0.8B Q4_0** as the downloadable model: 563 MB, about 700 MB of
   memory, about 12–15 s to the first word with the dot-product kernels;
   weakest at citing.
2. **Qwen3.5-2B Q4_0**: clearly better citations, but about 1.3 GB of memory
   and about 45 s to the first word even with the dot-product kernels.
3. **Both**: the 0.8B by default, the 2B as an optional "better, slower"
   download on phones with ample memory.
4. **GPU or NPU runtimes** (llama.cpp's Vulkan/OpenCL backends, LiteRT/
   MediaPipe, ExecuTorch, MLC): not measured. Each adds a runtime, model
   format or binary size the apps do not have; revisit if CPU performance
   proves insufficient on qualified phones.

## Recommendation

Option 3 on llama.cpp CPU, with three conditions found here:

- **Dot-product kernels are required** for on-device chat. They make the
  prompt about 3× faster and are the difference between about 45 s and
  about 15 s before the first word. The apps must choose them at run time,
  so phones without ARMv8.2 dot-product keep working (for example
  llama.cpp's per-CPU backend variants, or a second native build selected
  at start). Implementing that is LOCAL-002/LOCAL-003 work.
- **Short passage labels in the prompt.** Small models mangle the long
  evidence IDs. Label the six passages `[1]`–`[6]` in the prompt and map
  them back to the exact IDs before validation; validation stays as strict.
  Expected to remove most of the small models' rejections; to be measured
  with this suite (LOCAL-003).
- **Smaller prompt chunks** (64 tokens instead of 256) so a stop request
  takes effect within about a second even while the prompt is read.

## Decision

The owner accepted the recommendation on 2026-12-01: option 3 on llama.cpp
CPU (Qwen3.5-0.8B Q4_0 by default, Qwen3.5-2B Q4_0 as an optional download
on phones with 8 GB RAM), with dot-product kernels chosen at run time, short
`[1]`–`[6]` passage labels and 64-token prompt chunks, and the thresholds
below. The battery measurement is deferred by the owner; the thresholds stay
open to revision once a lower-end phone is measured.

## Qualified-device thresholds

On-device chat is offered only where all hold; otherwise the app explains
why and keeps LAN, localhost and hosted chat:

| Requirement | Threshold | Why |
|---|---|---|
| CPU | arm64-v8a with ARMv8.2 dot-product | 3× faster prompt; baseline ARMv8 gives ~45 s to the first word |
| Memory | 6 GB RAM, and at least 1 GB available when the model loads | 0.8B peak 743 MB at 8K; 2B 1.3 GB (2B only with 8 GB RAM) |
| Android | 8.0 (API 26), the app's minimum | |
| Storage | model size + 10% free (0.8B: ~620 MB; 2B: ~1.4 GB) | downloaded, not bundled |
| Context | 4K by default; 8K allowed with a warning | 8K roughly triples prompt time |
| First-token budget | measured ≤ 20 s for the apps' typical prompt on the device | otherwise warn before enabling |

These are drawn from one qualified device (the A54); a lower-end phone
should be measured before the thresholds are final.

## Not covered

- Battery drain (needs the phone off USB power; deferred by the owner on
  2026-12-01).
- The 2B's generation collapse on the dot-product run (confirm whether it is
  memory pressure).
- Answer correctness (owner's RAG-003 review) and Q4_0 rather than Q8_0
  quality.
- A second, lower-end device.
