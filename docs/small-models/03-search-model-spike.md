# Spike: which on-device search model, if any

Triage: ready-for-human
Type: task
Repos: alexandria
Part of: docs/small-models-spec.md

Spec: (a) On-device search → Spike first, Ship rule; Testing Decisions → Offline evaluation (search), Not automated; Further Notes (owner approves the spike report; held-out and development splits).

## What to build

No product code. Answer the spike's nine questions and record the result as a short report in this ticket's Notes:

1. The checkpoint: multilingual, under a licence that allows shipping it as a pack, covering all nine app languages (`src/locales/meta.ts`). English-only models are out.
2. Size on disk and memory at load, per quantisation.
3. Whether it loads and runs through candle or tract (both already in `src-tauri/Cargo.toml`) on macOS, Windows, Linux, iOS and Android, with no new native dependency.
4. Cold load time and time to embed one query on a low-end phone.
5. Vector width, and whether shortened vectors keep enough quality.
6. Quality on a relevance judgement set in each app language (typos, synonyms, cross-language queries), against keyword search alone (SQLite FTS5 with ranking and prefix matching).
7. Whether skill vectors computed at build time agree closely enough with query vectors computed on each platform to ship ready-made.
8. Time, battery and heat to index a catalogue of realistic size on a phone, and when indexing should run.
9. Where the pack is hosted, at which pinned revision, and how the download behaves on a metered connection (`src-tauri/src/net.rs` has the existing metered detection).

Also commit the relevance judgement set, split into a held-out set and a development set, as test data ticket 06 scores against. Throwaway measurement code stays off the default branch.

## Acceptance criteria

- [x] Notes hold the report: one answer per question, with the measurement behind each number and the device or platform it was taken on.
- [x] The report states whether a candidate meets the ship rule (works on all five platforms) and names the checkpoint, revision, file sizes and hashes for ticket 04; or says that none does.
- [x] The judgement set is committed with a held-out and a development split, covering all nine app languages, with the three query kinds labelled.
- [ ] The owner's approval of the report is recorded as a dated note before this ticket is set to done. If no candidate meets the ship rule, the owner decides what happens to tickets 04, 06 and 07; ticket 05 can still ship.

## Pointers

- `src-tauri/src/speech/registry.rs` (how packs are pinned today), `crates/alexandria-studio/src/jd_parser.rs` (the lexical matcher the ranking sits beside).
- Background: docs/cheap-model-use-cases-research.md.

## Notes

- 2026-12-05: ticket written with the spec.
- The current report is the 2026-12-06 section at the end. It supersedes the runtime, quality and agreement answers in the 2026-12-05 sections, which stay as history.

### 2026-12-05 owner decision

Keep the spike open and investigate why tract and ONNX Runtime produce different embeddings for the same fixed graph and inputs. Use the development split to localise the discrepancy. The measured report and the keyword-first release recommendation remain under review. The model pack and semantic-search rollout await a further decision.

### 2026-12-05 pre-approval measurement

**Ship decision pending.** No candidate has demonstrated the five-platform rule. The tested INT8 path also lost relevant results against keywords on held-out queries. Tickets 04, 06 and 07 await the owner's decision. Ticket 05 can proceed independently under the spec.

1. **Checkpoint.** The publisher tags `intfloat/multilingual-e5-small` MIT and lists en, zh, es, fr, hi, ur, te, mr and bn. Redistribution under MIT requires preserving the copyright and permission notice. The tested Xenova export names this base model. The upstream card is pinned independently of the export. Language tags establish claimed coverage. [Publisher card](https://huggingface.co/intfloat/multilingual-e5-small/blob/614241f622f53c4eeff9890bdc4f31cfecc418b3/README.md) · [Export card](https://huggingface.co/Xenova/multilingual-e5-small/blob/761b726dd34fb83930e26aab4e9ac3899aa1fa78/README.md) · [MIT terms](https://opensource.org/license/mit)
2. **Storage and load memory.** The two downloaded files total **135,137,323 bytes** (hashes below). On an Apple M4 Pro, macOS 27.3 ARM64, one fresh native tract process reported RSS of 2,719,744 bytes before graph parsing and 179,273,728 after constructing a runnable plan, before the first query. That run reads pretokenized IDs. A separate Python reference process sampled 53,035,008 bytes after imports, 444,612,608 after loading the tokenizer and 712,491,008 after creating the ONNX Runtime CPU session. These are point samples including process and allocator overhead. Upstream lists the following byte counts for other graphs. FP32 470,268,533, FP16 235,336,732, UINT8 118,054,630, `quantized` 118,308,185, BNB4 397,322,585, Q4 398,649,233 and Q4F16 204,777,691. Their load memory and local hashes are unmeasured. [Export inventory](https://huggingface.co/Xenova/multilingual-e5-small/tree/761b726dd34fb83930e26aab4e9ac3899aa1fa78/onnx)
3. **Runtime.** The macOS Rust probe linked the app's tract-onnx 0.21.10. Optimizing the supplied symbolic graph panicked in `wire_for_variable_n`. Merely setting concrete input shapes conflicted with stored symbolic annotations. Clearing intermediate `value_info` in memory and fixing all three i64 inputs to `[1,64]` produced a finite `[1,64,384]` output. A Linux x86-64 Docker container on the ARM64 Mac also ran all 18 fixed-shape inputs under the published tract 0.21.10 Python binding. The iOS 27.0 ARM64 simulator build linked and installed, but the device tool reported `DEVICE_IN_USE` at launch and again after a 45-second wait. There is no iOS inference result. The probes feed token IDs generated from the pinned tokenizer. App-side tokenization, arbitrary-length production input and packaging remain unverified. Android's allocated emulator was reserved, the local Windows VM was stopped, and Candle was not exercised.
4. **Low-end phone latency.** Device inventory exposed simulators and emulators. Cold process load and one-query latency on a physical low-end phone are unknown. Host load was already above the Mac's 14 logical CPUs. No latency is inferred from these runs.
5. **Vector width.** Masked mean pooling produces 384 values. For a width trial we kept the first 256 or 128 components and normalized again on both sides. On development, tract dense retrieval placed the judged target in the first five for 5/54, 5/54 and 6/54 queries at widths 384, 256 and 128. The corresponding unpadded ONNX Runtime reference found 41, 38 and 33. The tract retrieval result at full width is itself weak. No reduced width is validated. Held-out used 384 throughout.
6. **Search quality.** The table gives the held-out results in the same 149-entry mixed-language index for every query. Each cell counts queries whose labelled target appeared in the first five (six queries per locale). On all 54, FTS alone placed the target first 19 times and the tract hybrid 12 times. For typos, synonyms and cross-language queries respectively, FTS top-five hits were 16/18, 9/18 and 0/18. The tract hybrid gave 16/18, 5/18 and 2/18. The reference runtime uses the same serialized fixed graph and CPU inputs as the tract scoring run. It is an experimental control outside the app. The runtime discrepancy remains unexplained.
7. **Build-time skill vectors.** Replayed one development query per language and its target passage, using identical precomputed token IDs. The nine passages include eight taxonomy skills and one localized course. For macOS tract versus the fixed-graph ONNX Runtime reference, same-input cosine ranged from 0.74444 to 0.79401. Replacing the Mac tract passage vectors with reference vectors kept the native top result for only 2/9 queries. Linux tract versus Mac tract gave minimum cosine 0.99902 and median 0.99984 across the 18 vectors, yet substituting the Mac passage vectors kept the Linux native top result for only 7/9 queries. Nine passages can expose rank changes but cannot establish a general agreement tolerance. Ready-made skill vectors remain unvalidated.
8. **Indexing.** The bundled snapshot has 113 skills. The fixture adds 18 courses and 18 classrooms. At 384 float32 components the 149 raw vectors alone occupy 228,864 bytes by calculation. Phone catalogue build time, battery use and thermal response are unknown. For a device trial, queue changed entries off the typing path, begin the initial batch while idle and charging, and record elapsed time, charge/energy and OS thermal state against an idle control on the same physical device.
9. **Hosting and metering.** Hugging Face hosts both files at Xenova revision `761b726dd34fb83930e26aab4e9ac3899aa1fa78`. A local download verified both byte counts and SHA-256 digests below. For a future pack, ticket 04 requires displaying the size and waiting for the person's choice before transfer on metered data. The current detector uses Android's active-network metering and iOS's expensive/constrained path flags, treats unknown mobile state as metered, and reports desktop as unmetered. Search-pack download behavior on a metered device remains unmeasured. [Registry](../../src-tauri/src/speech/registry.rs) · [Detector](../../src-tauri/src/net.rs) · [Ticket 04](04-search-pack.md)

| Pinned input | Bytes | SHA-256 |
|---|---:|---|
| [onnx/model_int8.onnx](https://huggingface.co/Xenova/multilingual-e5-small/resolve/761b726dd34fb83930e26aab4e9ac3899aa1fa78/onnx/model_int8.onnx) | 118,054,593 | `4d24e2bc01a447951524466ef533e52944bf48509e6552810bcee1a2711cb02c` |
| [tokenizer.json](https://huggingface.co/Xenova/multilingual-e5-small/resolve/761b726dd34fb83930e26aab4e9ac3899aa1fa78/tokenizer.json) | 17,082,730 | `0b44a9d7b51c3c62626640cda0e2c2f70fdacdc25bbbd68038369d14ebdf4c39` |

| Query language | Queries | FTS5 | tract dense | FTS5 + tract | FTS5 + reference |
|---|---:|---:|---:|---:|---:|
| en | 6 | 3 | 0 | 2 | 4 |
| zh | 6 | 0 | 0 | 0 | 6 |
| es | 6 | 2 | 1 | 3 | 4 |
| fr | 6 | 2 | 1 | 2 | 4 |
| hi | 6 | 3 | 1 | 3 | 5 |
| ur | 6 | 3 | 1 | 4 | 5 |
| te | 6 | 4 | 1 | 3 | 3 |
| mr | 6 | 4 | 0 | 3 | 5 |
| bn | 6 | 4 | 0 | 3 | 5 |
| all | 54 | 25 | 5 | 23 | 41 |

**Reproduction.** Fixture commit `4ebcff54` adds [localized catalogue entries](../../crates/alexandria-studio/tests/fixtures/search-relevance/catalogue.jsonl), [development](../../crates/alexandria-studio/tests/fixtures/search-relevance/development.jsonl) and [held-out](../../crates/alexandria-studio/tests/fixtures/search-relevance/held-out.jsonl) judgements. Combine all 36 titles with the 113 skill rows from [the bundled taxonomy](../../bootstrap/public_taxonomy.json) at `f298420c`. Skill text is `name + ". " + description`. Each split has two purpose-written queries of each kind in each locale. Target IDs are disjoint across splits. `relevant_ids` gives the expected catalogue ID(s). These authored examples have one target each and await independent native-speaker review.

The FTS5 baseline indexes one text column with `unicode61 remove_diacritics 2`. Tokenize queries the same way, OR the quoted token prefixes, then sort by ascending BM25 and ID. For dense search, prepend `query: ` or `passage: `, tokenize one input at a time, pad to 64 with ID 1 and mask pads. Mean-pool the last hidden state over non-pad tokens, L2-normalize and rank by cosine. Fuse the top ten from each list with equal reciprocal-rank contributions `1/(60 + one-based rank)`, breaking ties by ID. Held-out labels did not set ranking parameters. macOS runs used Python 3.12.15, SQLite 3.53.1, NumPy 2.2.6, tokenizers 0.22.1, tract 0.21.10 and ONNX Runtime 1.23.2 CPU. Private experiment commit `b456fb2f` contains the exact runners and commands under `research/search-model-spike`.

Checks on the fixture and Notes passed `bash scripts/check-docs.sh` and `git diff --check`. The scorer verified the two file hashes, unique query IDs and text, two queries per language and kind in both splits, distinct target sets and the language direction of every judgement. The owner approval box is open.

### 2026-12-05 attention-mask diagnosis

**Spike open.** On macOS ARM64, optimized tract 0.21.10 reverses the scalar-left subtraction that builds the attention mask. The Bengali development query reproduced the discrepancy with the same fixed graph, three named int64 inputs, float32 hidden states and masked mean pooling. Prefix outputs 0–9 matched exactly. At node 10 (`/Sub`), tract gave −1 on all 37 pads where ONNX Runtime 1.23.2 gave +1. Multiplication by −FLT_MAX then gave pads a positive bias. Every first-layer attention row assigned about 0.9999998 of its mass to pads in tract and zero in the reference. Tapping those outputs preserved the full, optimized encoder's final states bit for bit on both engines.

An isolated opset-11 subtraction reproduced the sign error against ONNX ReferenceEvaluator. Typed tract returned +1. Optimized tract emitted `OptSubFByScalar`: its code generator swaps the operands, marks the operation as flipped, then selects the original subtraction kernel. A scalar on the right gave the correct sign in all three implementations. [ONNX Sub semantics](https://onnx.ai/onnx/operators/onnx__Sub.html#sub-7) · [tract code generator](https://github.com/sonos/tract/blob/621bc7723449df867a504588bbb83221e47efb3a/core/src/ops/binary.rs)

Private experiment `5122a236` froze the single-node rewrite `1 + Neg(mask)`, the full 384 components and the original ranking protocol. The same query's tract-to-reference cosine increased from 0.782661 to 0.997765. With all positions exposed to attention and the pooling mask held fixed, both tract graphs returned bit-identical hidden states. The standalone Rust probe's minimum/median cosine to the original reference across 18 development inputs rose from 0.74444/0.76909 to 0.99758/0.99948. Substituting the reference passage vectors preserved the native top result on 9/9 queries in that nine-passage probe, up from 2/9.

With the full 149-entry index, the rewrite gave a minimum reference cosine of 0.99776 across 54 development queries and 0.99576 across the passages. Both ORT graphs produced identical pooled vectors across all 203 inputs. Reference-built passages preserved the repaired tract index's top result for 52/54 queries. Agreement across all deployment platforms remains open.

### 2026-12-06 report for owner approval

**Recommendation.** Ship the meaning layer on multilingual-e5-small INT8 through tract, with no graph workaround: ticket 06 bumps the app's `tract-onnx` from 0.21.10 to 0.22.6, which fixes the mask bug upstream and passes the five-platform check below. Physical-phone speed, battery and heat are still unmeasured, so ticket 08's device check gates ticket 07's rollout; the keyword layer (ticket 05) ships either way.

**Why tract 0.22.6.** Upstream's 0.21.11 changelog lists "fix a bug around flipping substractions". A release bisection on the isolated scalar-left model gave −1 on pads in 0.21.10 and +1, matching ONNX Runtime and the ONNX reference, in every release from 0.21.11 to 0.21.20 and in 0.22.6. The same releases also optimize the unmodified symbolic upstream graph that panicked in 0.21.10. Unpadded inputs on that graph reached a minimum cosine of 0.99776 to the padded ONNX Runtime reference across the 18 probe inputs. Every 0.21.11+ release pins `half = "=2.4.1"`, while candle 0.8.4 needs `half ^2.5`, so the app lock cannot take a fixed 0.21 release. With `tract-onnx = "0.22"` a dry-run update resolves (tract 0.22.6, MSRV 1.85). The frozen `1 + Neg(mask)` rewrite gives bit-identical vectors to unmodified 0.21.20 and 0.22.6 on all 203 development inputs. It remains a fallback only if the bump is refused. The app's three Sentinel models (paste classifier, liveness, face detection) contain no `Sub` nodes, so the bug did not touch them. The bump still changes their runtime, so their tests rerun in ticket 06.

**Evidence, held-out split** (54 queries, 6 per language, same 149-entry index; cells count queries with the judged target in the first five unless named). Development gives the same picture: FTS5 23, tract 0.22.6 dense 41, fused 42 top-five hits.

| Search | Typos /18 | Synonyms /18 | Cross-language /18 | All, top 5 /54 | All, top 1 /54 | MRR@10 |
|---|---:|---:|---:|---:|---:|---:|
| FTS5 keywords only | 16 | 9 | 0 | 25 | 19 | 0.385 |
| FTS5 + tract 0.21.10 (in tree today) | 16 | 5 | 2 | 23 | 12 | 0.298 |
| tract 0.22.6 meaning only | 18 | 12 | 11 | 41 | 30 | 0.647 |
| FTS5 + tract 0.22.6, equal-weight fusion | 18 | 15 | 8 | 41 | 28 | 0.623 |
| FTS5 + ONNX Runtime 1.23.2 (reference) | 18 | 15 | 8 | 41 | 29 | 0.628 |

Per-language held-out top-five hits for FTS5 / tract 0.22.6 fused: en 3/4, zh 0/6, es 2/4, fr 2/4, hi 3/5, ur 3/5, te 4/3, mr 4/5, bn 4/5. Telugu is the one language where fusion lost a keyword hit. Equal-weight fusion also cut cross-language first places from 6 (meaning alone) to 2 on held-out, and from 6 to 1 on development. Ticket 06 should set fusion weights on the development split only. Held-out was replayed once per runtime for reporting; nothing was tuned on it.

**Five platforms** (tract 0.21.20 and 0.22.6 produce bit-identical vectors on the Mac; INT8 graph, one thread, inputs padded to 64 tokens). "Agreement" compares each platform's 203 development vectors (54 queries, 149 passages) with the Mac-built ones. Best / worst of 2–6 runs. Host load average was 15–75 throughout, so worst cases reflect contention, not the device.

| Platform | How it ran | Load | Warm embed, median | RSS after load | Min cosine to Mac | Same top 1 with Mac-built passages |
|---|---|---:|---:|---:|---:|---:|
| macOS 27.3, Apple M4 Pro | Rust binary | 0.26 / 1.6 s | 64 / 368 ms | 280–315 MB from 2 MB | — | — |
| iOS 27.0 simulator (iPhone 18 Pro) | Rust static library in a probe app | 0.66 / 6.1 s | 84 / 623 ms | 440–446 MB from 235–242 MB | 1.000000 | 54/54 |
| Android 9 arm64 emulator | Rust binary over adb | 1.0 / 3.9 s | 301 / 435 ms | 136–137 MB from 4 MB | 0.998584 | 54/54 |
| Android 16 arm64 emulator | Rust binary over adb | 1.4 / 3.4 s (one cold 22 s) | 299 / 446 ms | 139 MB from 5 MB | 0.999016 | 54/54 |
| Linux x86-64 (amd64 container emulated on ARM64, 1 vCPU) | released tract wheel | 1.1 / 2.8 s | 216 ms | not measured | 0.997389 | 54/54 |
| Windows 11 ARM64 VM (x64 Python under emulation) | released tract wheel | 1.2 / 12.1 s | 240 / 288 ms | not measured | 0.997389 | 54/54 |

Development top-five hits were the same with each platform's own passages and with Mac-built passages (41/41 on arm64, 42/42 on x86-64). Top-five sets matched exactly on arm64 and in 40/54 queries on x86-64.

**Answers.**

1. **Checkpoint.** `intfloat/multilingual-e5-small`, MIT, via the Xenova ONNX export at revision `761b726dd34fb83930e26aab4e9ac3899aa1fa78` (files and hashes in the 2026-12-05 table). The MIT notice must ship with the pack. The publisher's language tags cover all nine app languages; the judgement set exercises all nine.
2. **Size and memory.** INT8 graph 118,054,593 bytes, tokenizer 17,082,730 bytes, 135,137,323 in all. Memory after building the runnable plan is in the table: about 132–135 MB added on Android, 198–209 MB on the iOS simulator and 278–312 MB on macOS (process RSS point samples). Other quantisations keep their upstream sizes from the 2026-12-05 note and are unmeasured. The 149 vectors at 384 float32 values take 228,864 bytes.
3. **Runtime.** tract loads and runs the graph on all five platforms with no new native dependency: Rust on macOS, the iOS simulator (an iOS device library also built) and Android; tract's released wheel on Linux and Windows. Linux and Windows ran x86-64 under emulation on ARM hosts, and the mobile runs used a simulator and emulators, not phones. App-side tokenization works in pure Rust: `tokenizers` 0.22.2 with default features off and `fancy-regex` gave identical IDs for all 203 inputs and pulls in no C library. It is a new Rust dependency for ticket 06. Candle was not exercised; see the survey.
4. **Low-end phone.** Not measured: no physical phone was available. On arm64 emulators a query took 0.3–0.45 s at 64 padded tokens. On the Mac the unmodified symbolic graph embedded the nine probe queries (12–27 tokens) in a 33 ms median unpadded versus 67 ms padded, so ticket 06 should not pad queries. Ticket 08 measures the real phone.
5. **Vector width.** 384. On development with tract 0.22.6, top-five hits for meaning alone were 41, 37 and 33 at 384, 256 and 128 values, and 42, 40 and 33 fused. Ship 384; the saving from shorter vectors is under 0.1 MB for this catalogue.
6. **Quality.** See the evidence table: +16 held-out top-five hits over keywords alone: two typos, six synonyms and eight cross-language queries.
7. **Ready-made skill vectors.** Yes, when built with the same tract release, graph and input protocol as the device. Every platform kept the Mac-built index's top result for 54/54 development queries, with minimum cosine 0.99739. Key the vectors by taxonomy digest, pack revision and tract version. As a canary, the device embeds one skill on first load and recomputes all skill vectors locally if its cosine to the shipped vector is below 0.99.
8. **Indexing.** Battery and heat not measured. By calculation from warm medians, the 149 entries would take about 10 s on the Mac, 45–66 s on the emulators and 13–93 s on the iOS simulator. Courses and classrooms change rarely, so index new or changed entries one at a time off the typing path. Run the initial batch when the app is idle, preferably charging. Ticket 08 records elapsed time, charge and thermal state on a phone.
9. **Hosting.** Hugging Face at the pinned revision above, as the speech packs are. Ticket 04 shows the 135 MB size and waits for the person's choice on a metered connection, using the existing detector. Download behaviour on a metered phone is not measured.

**Runtime survey.**

| Option | Verdict |
|---|---|
| tract 0.22.6 | Chosen. Already in the app at 0.21.10; pure Rust plus its own kernels; fixes the bug; lock resolves with candle 0.8. |
| tract 0.21.10 + graph rewrite | Fallback only. Works, but carries a patched graph and the symbolic-shape panic. |
| tract 0.21.11–0.21.20 | Rejected: `half = "=2.4.1"` conflicts with candle 0.8. |
| tract 0.23.11 | Not needed now; MSRV 1.91 and a renamed Python API. Not run in Rust. |
| candle 0.8 (in tree) | Rejected: its BERT model has no INT8 path, so the pack would hold 235–470 MB of FP16/FP32 weights through a second implementation. Not exercised. |
| ONNX Runtime (`ort` 2.0 rc), fastembed | Rejected: a native library per platform, which the spec rules out. ONNX Runtime stays the offline reference. |
| candle-onnx 0.11, rten 0.28, burn-onnx 0.22 | Rejected: a second pure-Rust runtime adds dependencies and fresh INT8 operator validation with no gain over tract. |
| wonnx 0.5.1 | Rejected: GPU-only and unmaintained since 2023-09. |
| llama.cpp (`llama-cpp-2`) | Rejected: C++ native dependency. |
| model2vec-rs 0.6 (static embeddings) | Not tested; worth trying only if ticket 08 finds the transformer too slow on phones. |

**Measurement code.** The research scaffolding (runners, probes, reproduction notes and the per-locale, per-kind retrieval metrics) stays in the private research commits `b456fb2f`, `5122a236`, `16213fc8` and the 2026-12-06 commit, and off the default branch, as this ticket requires. No model weights, ONNX files or binaries are committed. What ticket 06 needs goes into product code instead: a parity test (scalar-left subtraction and one development query against a stored reference vector, cosine ≥ 0.99) and the scorer, re-implemented as a Rust test over the committed judgement fixtures.

**Owner decisions needed.**

1. Approve this report and its recommendation: multilingual-e5-small INT8 at the pinned revision, through tract 0.22.6, with ready-made skill vectors.
2. Accept simulator, emulator and VM evidence as meeting the five-platform ship rule, with phone latency, memory, battery and heat measured in ticket 08 before ticket 07 rolls out. The alternative is to require a physical-phone run before tickets 04 and 06 start.
3. Approve the two dependency changes ticket 06 makes: `tract-onnx` 0.21 → 0.22 (also used by Sentinel) and the pure-Rust `tokenizers` crate.
4. Decide whether the research commits are kept, for example pushed as a branch. They are not merged.
5. The independent native-speaker review of the judgement set, noted on 2026-12-05, is still open.
