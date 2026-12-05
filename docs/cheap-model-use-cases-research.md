# Cheap-model use cases: Jev, small hosted models and on-device inference

Status: research snapshot (2026-12-05); prices, model ids and limits reflect the research date and change often.

**Researched:** 2026-12-05
**Scope:** Where Jev, a cheap hosted model, a small embedding model or an
on-device model would make the app or Alexandria Cloud more accurate, faster or
nicer to use, and where a model must not be used. Covers what exists today,
first-party prices, a ranked inventory, and the shared plumbing. Research only:
nothing was built, configured or sent to a provider.
**Method:** Code claims cite `path:line` at app commit `a6b317e0`, Cloud commit
`a7f8c1a` (prefixed `alexandria-cloud/`) and monitoring commit `d64abdd`
(prefixed `alexandria-monitoring/`). External claims cite the provider's own
page, read on 2026-12-05. **Estimate** marks a figure derived here rather than
read from a source; **unverified** marks something no first-party page settled.

## Bottom line

1. **Jev is a decision model, not a writer.** It answers typed questions
   (choice, score, yes/no) about text you send and cannot generate prose
   ([TypeSafe docs](https://docs.typesafe.ai/)). At $0.042 per million input
   tokens with free output it is the cheapest hosted option found, so it fits
   every "classify, rank, check, route" job and none of the "draft, explain,
   summarise" jobs.
2. **Most learners have no provider key, so hosted models reach few of them.**
   Every model call in the app uses the user's own key
   ([ai-chat-spec.md](ai-chat-spec.md) §26, "Provider terms"). The improvements
   that reach everyone are local: embeddings, the Whisper packs already
   shipped, and content computed once when an author publishes.
3. **The largest single saving is in Cloud.** Job-description reading calls
   `claude-opus-5` (`alexandria-cloud/src/llm/mod.rs:30`) with the whole skill
   catalogue in every request and no prompt cache. A current small model is
   about 50 times cheaper per token for a closed-taxonomy extraction that
   Cloud's own guide says a small model handles
   (`alexandria-cloud/docs/self-hosting-the-model.md:94`).
4. **Search is the largest quality gap.** App search is SQL `LIKE` and
   substring matching with no ranking, typo tolerance or synonyms beyond a
   hand-written list for 35 of 113 skills. A local index and a small
   multilingual embedding model fix that offline, for free.
5. **Precompute beats runtime inference** for captions, hints, summaries,
   synonyms, skill vectors and interview kits: one call at author time, zero
   calls, zero latency and no key for learners.

## Part A. What exists today

### Jev

| Fact | Value | Source |
|---|---|---|
| Vendor and kind | TypeSafe AI "System One" model: returns typed decisions and probabilities, "No text generation, no parsing" | [docs.typesafe.ai](https://docs.typesafe.ai/) |
| Endpoint | `POST https://api.typesafe.ai/v1/systemone`, bearer key | `crates/alexandria-decisions/src/lib.rs:219`, `:331`; [API](https://docs.typesafe.ai/api) |
| SDK | None. A hand-written `reqwest` client in an MIT/Apache crate that Cloud and monitoring vendor | `crates/alexandria-decisions/src/lib.rs:259-292` |
| Model pin | `jev-1.13.0`; a response naming another model is rejected | `crates/alexandria-decisions/src/lib.rs:13`, `:133` |
| Current vendor release | `jev-1.14.0`, available from 2026-10-14, same price, adds image "Box" questions | [Models](https://docs.typesafe.ai/models) |
| Request shape | `{model, state, questions}`; questions are `choice`, `score` or `noul`; no prompt, no streaming, no schema needed because answers are typed | `crates/alexandria-decisions/src/lib.rs:17-31`, `:94-99` |
| Response | Per question: choice, per-option probabilities, confidence; plus `usage` | `crates/alexandria-decisions/src/lib.rs:45-62`, `:81-92` |
| Local limits | 32,000 encoded bytes, 128 questions, 4 in flight, 200,000 byte-units per scope per hour, 2 s connect, 5 s total, 1 MB response, no redirects, no retries | `crates/alexandria-decisions/src/lib.rs:14-15`, `:262-264`, `:289`, `:222`, `:342` |
| Vendor limits | 64k tokens per request, 32k per question | [Models](https://docs.typesafe.ai/models) |
| Prompt caching, batch | None offered | [Models](https://docs.typesafe.ai/models) |
| Result cache | None across profiles or tenants | [jev-integration.md](jev-integration.md) §Transport |

**Who holds the key.** In the app, the user: it is typed into **AI provider API
key**, stored in the profile's encrypted `studio_secrets` row `jev`
(`src-tauri/src/commands/decisions.rs:63`, `:213`) and sent from the device
straight to the provider through a client pinned to public addresses
(`src-tauri/src/commands/decisions.rs:228-232`). In Cloud and monitoring, the
operator: `ALEXANDRIA_JEV_API_KEY` and `MONITOR_JEV_API_KEY`
(`alexandria-cloud/src/decisions.rs:15`,
`alexandria-monitoring/observer/src/main.rs:2203`).

**Gates.** Off by default; per-task opt-in; `shadow` returns nothing to the UI;
`assist` needs the operator variable `ALEXANDRIA_JEV_APPROVED_TASKS`
(`src-tauri/src/commands/decisions.rs:179-197`). Cloud adds a per-organisation
mode set by an operator command (`alexandria-cloud/src/decisions.rs:33-37`).
No task is approved for assist yet ([jev-integration.md](jev-integration.md)).

### Every model call site

| # | Where | Provider and model | What it does |
|---|---|---|---|
| 1 | `decision_learning_review` (`src-tauri/src/commands/decisions.rs:318`) | Jev | For up to 24 shortlisted skills, classifies relation, Bloom level and supporting passage of a goal, job description or document (`crates/alexandria-decisions/src/learning.rs:12`, `:44-67`) |
| 2 | `decision_content_review` (`src-tauri/src/commands/decisions.rs:400`) | Jev | Four checks of a Studio draft against sources, outcome and prerequisites |
| 3 | `decision_search` (`src-tauri/src/commands/decisions.rs:447`) | Jev | Relevance of up to 80 local search results; reorders them (`src/composables/useOmniSearch.ts:171-176`) |
| 4 | `decision_tutor_review` (`src-tauri/src/commands/decisions.rs:497`) | Jev | Is the tutor's answer supported by the lesson; routes the question |
| 5 | AI chat (`src-tauri/src/ai_chat/run.rs`) | User's connection: OpenAI-compatible, native Anthropic (`crates/alexandria-ai/src/anthropic.rs:34`) or Responses | Streaming chat, Learn and Practice, Allow / Don't allow action cards |
| 6 | Lesson tutor `studio_ask_tutor` (`src-tauri/src/commands/studio.rs:130`) | User's connection | One non-streaming request with the lesson, thread and question |
| 7 | Studio runs `studio_start_run` (`src-tauri/src/commands/studio.rs:392`) | User's connection, per role (`crates/alexandria-studio/src/model.rs:5-6`) | Drafts lessons, essays and quizzes; 4,096 output tokens, JSON by instruction only (`crates/alexandria-studio/src/provider.rs:104`, `crates/alexandria-studio/src/store.rs:624-627`) |
| 8 | Generated probe (`src-tauri/src/assessment/llm_probe.rs:1-30`) | Sponsor's saved connection | One follow-up question after a submitted attempt, with consent; 1,024 output tokens (`:72`) |
| 9 | Cloud job-description reading (`alexandria-cloud/src/http/talent.rs:598`) | `claude-opus-5` or a self-hosted OpenAI-compatible server (`alexandria-cloud/src/llm/mod.rs:30`, `:445`) | Draft role requirements under a JSON schema whose `skill_id` is an enum of the taxonomy (`alexandria-cloud/src/llm/jd.rs:159`); 16,000 output tokens (`:380`) |
| 10 | Cloud Jev check (`alexandria-cloud/src/http/talent.rs:624`) | Jev | Re-classifies the extracted candidates |
| 11 | Monitoring (`alexandria-monitoring/observer/src/relay_observations.rs:252`, `:306`) | Jev, rubric `incident-v1` | Classifies a relay alert from counter deltas |
| 12 | UI translation script (`scripts/i18n/translate.mjs:73`) | `claude-sonnet-5` | Developer tool: machine-drafts the eight non-English locales |

Not used anywhere: text embeddings, prompt caching (`cache_control`), batch
APIs, or structured-output parameters in the app's adapters. Cloud's
job-description call is the only one that sets a JSON schema
(`alexandria-cloud/src/llm/mod.rs:367`, `:437`).

### Other AI-adjacent features

- **Search.** Catalog search is `LIKE` ordered by publish date
  (`src-tauri/src/commands/catalog.rs:51`, `:69`); skill search is `LIKE` on
  name and description (`src-tauri/src/commands/taxonomy.rs:234`); courses and
  classrooms are filtered with `includes()` in the webview
  (`src/composables/useOmniSearch.ts:250-259`). FTS5 exists only for chat
  history (`src-tauri/src/db/ai_chat_search.sql:10`).
- **Local skill matching.** Whole-phrase match on skill names and a
  comma-separated alias list, scored by phrase length
  (`crates/alexandria-studio/src/jd_parser.rs:64`, `:72`); aliases are
  hand-written for 35 skills (`src-tauri/src/db/bundled.rs:541`). The Jev
  shortlist counts shared words (`crates/alexandria-decisions/src/learning.rs:141-167`).
- **Learning path.** Graph order over prerequisites; suggested courses are
  `ORDER BY title LIMIT 3` (`crates/alexandria-studio/src/skills.rs:315`).
- **Interview assistant.** Follow-ups and the summary draft are keyword rules
  and a template (`src-tauri/src/commands/interview.rs:631`, `:924`), by
  design "deterministic local helpers" ([interview-assistant.md](interview-assistant.md)).
- **Speech.** Whisper on candle, CPU, offline, as downloadable packs for the
  Language Lab plugin's pronunciation check (`src-tauri/src/speech/mod.rs:1-15`).
- **Captions.** The lesson video player's captions button reports that
  captions are not available yet (`src/components/course/VideoPlayer.vue:359-362`).
- **Essays.** Scored as submitted and reviewed later by a person
  (`src/components/course/EssayInput.vue:141`).
- **Cloud matching.** Deterministic: SQL over skill ids, then graph and Bloom
  arithmetic with no ranking number (`alexandria-cloud/src/talent_index.rs:82`,
  `alexandria-cloud/src/projection.rs:9-24`).

### On-device inference already in the tree

| Runtime | Used for | Model and size |
|---|---|---|
| `tract-onnx` 0.21 (`src-tauri/Cargo.toml:137`) | Paste classifier, face detection, liveness | `paste-v1.onnx` 4.7 KB, `yunet.onnx` 230 KB, `minifasnet-v2-80.onnx` 1.7 MB, bundled in `src-tauri/resources/sentinel/` |
| `candle-core`/`candle-nn` 0.8 (`src-tauri/Cargo.toml:138-139`) | Per-user keystroke and mouse models, trained on device | No shipped weights |
| `candle-transformers` 0.8 (`src-tauri/Cargo.toml:142`) | Whisper pronunciation packs | tiny.en q8 41.8 MB, tiny multilingual q8 41.8 MB, base.en 290 MB, downloaded (`src-tauri/src/speech/registry.rs:121`, `:146`, `:171`) |
| `wasmtime` 36.0.23 (`src-tauri/Cargo.toml:315-342`) | Deterministic grader plugins | Not a model runtime |

A BERT-class embedding model would reuse `candle-transformers` or `tract` and
the pack download path. Whether a given checkpoint loads on all five platforms
is **unverified** and needs a build spike.

### Rules that already constrain AI

| Rule | Governing text |
|---|---|
| The UI never names Jev | "UI copy never names the underlying provider behind "Optional AI checks"" ([ai-chat-spec.md](ai-chat-spec.md) §23.15); labels are **Optional AI checks**, **AI provider API key**, **Check with AI** ([jev-integration.md](jev-integration.md)) |
| Jev proposes only | "It proposes structured checks; it does not generate course prose, grade assessments, establish proficiency, issue credentials, change prerequisites, or make governance decisions" ([jev-integration.md](jev-integration.md)) |
| Credential grading is deterministic and re-derivable | Artifact grader plugins are core because "Scores must be re-derivable by anyone" ([enterprise-boundary.md](enterprise-boundary.md)); a plugin carries "a deterministic `grader.wasm` for credential-bearing assessments" ([plugins.md](plugins.md)); new plugin credentials need the exact bundled manifest and grader bytes (workspace `AGENTS.md`, Credential authority) |
| No model-graded items in hosted banks | "Free-text items graded by a model are not part of hosted banks and are refused" (`alexandria-cloud/src/item_bank.rs:11-12`) |
| Formative and credential-bearing stay apart | "Separate formative AI practice from credential-producing assessments" ([ai-chat-spec.md](ai-chat-spec.md) §2.8); the tutor "cannot grade its own practice into a verified credential" (§13) |
| No AI during an attempt | "AI assistance is unavailable while an assessment attempt or interview check is active" ([ai-chat-spec.md](ai-chat-spec.md) §2.12); enforced in `crates/alexandria-studio/src/gate.rs:23`. The one exception is the consented generated probe ([sentinel.md](sentinel.md) §Probes) |
| No silent hosted side-calls | "Do not call a cloud embedding, transcription, OCR, or reranking service silently. Such a call is another external disclosure" ([ai-chat-spec.md](ai-chat-spec.md) §10); "Never silently fall back to cloud" (§18) |
| Minors | Under 13: on-device or own-network models only. 13 to 17: guardian approval per remote endpoint, and never vendors whose terms require adults ([ai-chat-spec.md](ai-chat-spec.md) §26; `src-tauri/src/ai_access.rs:87`). Optional AI checks are refused under 13 (`src-tauri/src/ai_access.rs:128-131`). Guardians see a connection's name, endpoint and model, "never chat content" |
| The user's own key | "every AI request uses the user's own developer API key, billed to the key's owner" ([ai-chat-spec.md](ai-chat-spec.md) §26) |
| Speech stays local | "Alexandria does not fall back to a hosted transcription service" ([interview-assistant.md](interview-assistant.md)) |
| No model judges integrity | Cloud lists "A model that adjudicates cheating" as not built: "Integrity signals go to a named human reviewer" (`alexandria-cloud/docs/design.md:122`); "Do not attempt to detect AI-written prose in open-ended answers" ([ai-chat-spec.md](ai-chat-spec.md) §13A) |
| No candidate score or forecast | "nothing here produces a single ranking number" (`alexandria-cloud/src/projection.rs:17-24`) |
| Cloud opt-in | "A deployment-level switch alone never opts every organization into sending its documents" (`alexandria-cloud/docs/jev-contracts.md:43`); `ALEXANDRIA_LLM_SELF_HOSTED_ONLY` makes the hosted backend unreachable (`alexandria-cloud/src/llm/mod.rs:216`) |
| Offline first | Every feature needs a local result that stands on its own: "local results appear first… local ordering remains on failure" ([jev-integration.md](jev-integration.md)) |

## Part B. Prices and sizes (read 2026-12-05)

USD per million tokens, standard tier, text.

### Hosted decision and generative models

| Model | Input | Cached input | Output | Batch | Context | Structured output | Latency class | Source |
|---|---|---|---|---|---|---|---|---|
| Jev (`jev-1.13.0`, `jev-1.14.0`) | $0.042 | none | free | none | 64k per request | Typed answers by design | No figure published; "Adding questions barely changes the response time" | [Models](https://docs.typesafe.ai/models), [intro](https://docs.typesafe.ai/) |
| Claude Haiku 5.5 (`claude-haiku-5-5`), prompts up to 100k tokens | $0.10 | $0.01 read; $0.125 write (5 min) | $0.50 | 50% off | 1M | Yes | "Fastest" in the lineup | [Pricing](https://platform.claude.com/docs/en/about-claude/pricing), [model page](https://platform.claude.com/docs/en/models/haiku-5-5/overview), [structured outputs](https://platform.claude.com/docs/en/build-with-claude/structured-outputs) |
| Claude Haiku 5.5, prompts over 100k tokens | $0.50 | $0.05 | $2.50 | 50% off | 1M | Yes | same | same |
| Claude Haiku 4.5 | $1 | $0.10 | $5 | 50% off | 200k | Yes | not stated | [Pricing](https://platform.claude.com/docs/en/about-claude/pricing) |
| Claude Sonnet 5.5 (reference) | $2 | $0.10 | $10 | 50% off | 1M | unverified | "Fast" | same |
| Claude Opus 5 (what Cloud calls today) | $5 | $0.50 | $25 | 50% off | 1M | Yes (Cloud uses it) | not stated | same |
| OpenAI `gpt-6-luna` | $0.10 | $0.01 | $0.50 | 50% off | 1.05M | Yes | not stated | [Pricing](https://developers.openai.com/api/docs/pricing), [model page](https://developers.openai.com/api/docs/models/gpt-6-luna) |
| OpenAI `gpt-5.4-nano` | $0.20 | $0.02 | $1.25 | $0.10 / $0.625 | unverified | unverified | not stated | [Pricing](https://developers.openai.com/api/docs/pricing) |
| OpenAI `gpt-5-nano` | $0.05 | $0.005 | $0.40 | $0.025 / $0.20 | unverified | unverified | not stated | same |
| OpenAI `gpt-5.4-mini` | $0.75 | $0.075 | $4.50 | $0.375 / $2.25 | unverified | unverified | not stated | same |
| Gemini `gemini-3.5-flash-lite` | $0.30 | $0.03 plus storage | $2.50 | $0.15 / $1.25 | unverified | unverified | "Fastest and most cost-effective 3.5-generation model" | [Pricing](https://aistudio.google.com/docs/pricing), [Models](https://aistudio.google.com/docs/models) |
| Gemini `gemini-3.1-flash-lite` | $0.25 | $0.025 plus storage | $1.50 | $0.125 / $0.75 | unverified | unverified | not stated | same |
| Gemini `gemini-2.5-flash-lite` (existing users only) | $0.10 | $0.01 plus storage | $0.40 | $0.05 / $0.20 | unverified | unverified | not stated | same |
| Gemini `gemini-3.8-flash` | $0.75 until 2026-12-31, then $1.50 | $0.075, then $0.15 | $3.75, then $7.50 | half | unverified | unverified | not stated | [Pricing](https://aistudio.google.com/docs/pricing) |
| `openai/gpt-oss-20b` on Groq (open weights, hosted) | $0.17 | not stated | $0.36 | not stated | 131k | unverified | 1,000 tokens/s | [Groq models](https://console.groq.com/docs/models) |

Notes read from the same pages: Claude 4.7 and later count roughly 30% more
tokens for the same text; Haiku 5.5's minimum cacheable prompt is 512 tokens;
Jev's long-context header raises both limits to 262k at the same price, with a
warning that it gets slower and may lose accuracy. Google's Gemini API is
already barred for minors in the app (`crates/alexandria-ai/src/terms.rs:61`).

### Open weights for local or self-hosted use

| Model | Size | Context | Licence | Notes | Source |
|---|---|---|---|---|---|
| Gemma 4 E2B | 2.3B effective parameters (5.1B with embeddings) | 128k | Apache 2.0 | Text, image, audio; "over 140 languages"; native function calling; built for laptops and phones. Memory per quantisation is **unverified** | [Model card](https://gemma.ai/models/gemma-4/model-card/) |
| Gemma 4 E4B | 4.5B effective (8B with embeddings) | 128k | Apache 2.0 | Same family | same |
| Gemma 4 on the Gemini API | — | — | — | Free tier only; no paid tier | [Pricing](https://aistudio.google.com/docs/pricing) |
| Whisper tiny / base | 41.8 MB / 290 MB as shipped | — | MIT | Already in the app | `src-tauri/src/speech/registry.rs` |

Phi, Llama and Qwen small models were not priced from a first-party page in
this pass. Groq lists `llama-3.1-8b-instant` at 560 tokens/s with price on
request, and a preview Qwen at $0.80 / $4.00
([Groq models](https://console.groq.com/docs/models)).

### Embedding models

| Model | Where | Price or size | Dimensions | Languages | Licence | Source |
|---|---|---|---|---|---|---|
| OpenAI `text-embedding-3-small` | Hosted | $0.02 | unverified | unverified | — | [Pricing](https://developers.openai.com/api/docs/pricing) |
| Gemini `gemini-embedding-001` | Hosted | $0.15 | unverified | unverified | — | [Pricing](https://aistudio.google.com/docs/pricing) |
| Gemini `gemini-embedding-2` | Hosted | $0.20 text; $0.10 batch | unverified | unverified | — | same |
| EmbeddingGemma (v1) | Device | 300M parameters; file size and memory **unverified** | 768, truncatable to 512 / 256 / 128 | "100+" | Google terms of use | [Model card](https://gemma.ai/models/embeddinggemma/model-card-v1/) |
| EmbeddingGemma 2 | Device | 740M total; 270M with vision and audio encoders disabled | 768, truncatable | "100+" | Apache 2.0 | [Model card](https://gemma.ai/models/embeddinggemma/model-card-v2/) |
| `multilingual-e5-small` | Device | Parameter count and file size **unverified** today | unverified | 93 language codes including hi, ur, te, mr, bn, zh, es, fr | MIT | [Model card source](https://huggingface.co/intfloat/multilingual-e5-small/raw/main/README.md) |
| `all-MiniLM-L6-v2` | Device | 22.7M parameters (**estimate**: about 90 MB at 32-bit) | 384 | English only | Apache 2.0 | [Model card](https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2) |
| `bge-small-en-v1.5` | Device | 33.4M parameters (**estimate**: about 130 MB at 32-bit) | 384 | English only | MIT | [Model card](https://huggingface.co/BAAI/bge-small-en-v1.5) |

EmbeddingGemma v1 at 128 dimensions scores 58.23 on MTEB Multilingual v2
against 61.15 at 768, and its 4-bit quantised checkpoint scores 60.62, so small
vectors and small files cost little quality (model card v1). The app ships nine
languages (`src/locales/meta.ts:29-37`), which rules out the two English-only
models for anything but English content.

### What a use costs (estimates)

Assumptions: 2.5 characters per token on current Claude models; a
job-description request of about 10,000 input tokens (catalogue 7,500, document
2,500) and 2,000 output tokens; a tutor turn with a 20 KB lesson (8,000 tokens)
and a 500-token answer. Thinking tokens are extra output.

| Use | Model | Per use |
|---|---|---|
| Job-description reading, as today | Claude Opus 5 | about $0.10 |
| Same, small model | Claude Haiku 5.5 | about $0.002 |
| Same, catalogue read from cache | Claude Haiku 5.5 | about $0.0013 |
| Tutor turn, lesson resent | Claude Sonnet 5.5 | about $0.021 |
| Tutor turn, lesson resent | Claude Haiku 5.5 | about $0.001 |
| Tutor turn, lesson read from cache | Claude Haiku 5.5 | about $0.0003 |
| Search rerank, 80 results | Jev | about $0.0003 if the query is billed once |
| Goal or document check, 24 skills, 72 questions | Jev | $0.0003 to $0.006 depending on whether shared state is billed once or per question (**unverified**) |
| One hour of lesson audio | `gpt-4o-mini-transcribe` $0.003/min; Groq `whisper-large-v3-turbo` $0.04/hour | $0.18; $0.04 |
| Anything on device | Whisper, embeddings, Gemma | $0 |

## Part C. Use-case inventory

Tiers: **E** local embedding, **L** small local model, **J** Jev,
**C** cheap hosted generative, **S** strong model. Effort: S under a week,
M one to three weeks, L more.

### App, ranked

| # | Opportunity and where | What the model does | Better because | Tier, runs where | Cost, latency | Risk | Fallback | Effort |
|---|---|---|---|---|---|---|---|---|
| 1 | Hybrid local search: top-bar search, catalog, skill pickers (`src/composables/useOmniSearch.ts`, `src-tauri/src/commands/catalog.rs:51`) | FTS5 keyword ranking plus cosine similarity over vectors of skills, courses and lessons | Typos, synonyms, other-language queries and ranking; results today are unranked substring hits | E, device | $0; tens of ms (**estimate**, needs a benchmark) | Low: nothing leaves the device | FTS5, then today's `LIKE` | M |
| 2 | Goal, job-description and document to skills (`crates/alexandria-studio/src/jd_parser.rs:72`, `crates/alexandria-decisions/src/learning.rs:141`); also onboarding goals | Embedding shortlist replaces word overlap; Jev then classifies relation, level and evidence as now | Recall: Jev "cannot recover candidates absent from retrieval" ([jev-integration.md](jev-integration.md)) | E device, then J with the user's key | $0 local; Jev well under $0.01; 5 s cap | Low to medium: source text goes to the provider only on **Check with AI** | Local lexical matches, unchanged | S to M |
| 3 | Chat and lesson tutor running cost (`crates/alexandria-ai/src/anthropic.rs`, `src-tauri/src/commands/studio.rs:130`) | Prompt-cache the lesson and instructions; suggest a small model as the default; auto-title threads | A tutor turn drops from about $0.021 on a mid-tier model to about $0.0003 on a small one with the lesson cached, and starts faster; titles are manual today (`src-tauri/src/ai_chat/store.rs:187`) | C, user's key | See table; faster first token | Low: same data, same destination | No change in behaviour when a provider has no cache | S |
| 4 | Author-time generation in Studio (`crates/alexandria-studio/src/store.rs:620-630`) | Provider-enforced JSON for quizzes and essays; three-step hint ladders for code and practice items; lesson summary, key terms, flashcards; image alt text | Fewer failed runs than "return only valid JSON"; learners get hints and summaries offline with no key | C, author's key, or L through a local connection | About $0.001 to $0.003 per lesson on a small model; seconds, off the learner's path | Low: author's own content; existing review-and-apply stays | Author writes by hand, as now | M |
| 5 | Lesson captions and transcript search (`src/components/course/VideoPlayer.vue:359`) | Whisper transcribes at publish time; a caption file ships in the course; transcript text joins the search index | Accessibility and search inside video; the button exists and does nothing yet | L, author's device; learners may generate locally for uncaptioned video | $0 local | Low. Tiny models mishear non-English speech, so captions are marked machine-made until the author reviews | No captions | M to L |
| 6 | Skill aliases in all nine languages (`src-tauri/src/db/bundled.rs:541`) | One batch job drafts aliases and common misspellings for all 113 skills; a person reviews; they ship in the taxonomy | The lexical matcher improves for every learner offline; 78 skills have no alias today | C or S once, by maintainers | Cents in total, batch at half price | Low; changes the taxonomy digest, so Cloud re-imports | Current aliases | S |
| 7 | Course suggestions on a learning path (`crates/alexandria-studio/src/skills.rs:315`) | Rank courses for a skill by similarity to the goal text instead of alphabetically | The first three courses are the relevant ones | E, device | $0 | Low | Alphabetical | S, after 1 |
| 8 | Essay and instructor review assist (`src/components/course/EssayInput.vue:141`) | Jev scores a response against the author's rubric levels, with confidence; shown to the learner as practice feedback and to the instructor as a starting point | Faster formative feedback; calibrated score rather than prose | J, user's key | Under $0.001; 5 s cap | Medium: learner text leaves the device; never a grade; refused under 13 | Human review only, as now | M |
| 9 | Interview follow-ups and summary draft (`src-tauri/src/commands/interview.rs:631`, `:924`) | A local model proposes follow-ups from the transcript and drafts the summary | Better than keyword rules | L only, desktop | $0; seconds | High sensitivity: transcripts stay on the device, so no hosted tier | Keyword rules, as now | M |
| 10 | Incoming discussion triage (`src-tauri/src/db/discussions.rs:128`) | Classify a post against the five existing report reasons to order a moderator's queue | Less reading | L or E, device | $0 | Medium: must not hide content on its own | Reports as now | M |

### Cloud, ranked

| # | Opportunity and where | What the model does | Better because | Tier, runs where | Cost, latency | Risk | Fallback | Effort |
|---|---|---|---|---|---|---|---|---|
| 1 | Job-description reading on a small model (`alexandria-cloud/src/llm/mod.rs:30`, `alexandria-cloud/src/llm/jd.rs:362-380`) | Same schema-constrained extraction; catalogue cached; Jev check stays | About 50 times cheaper and faster for the same pipeline | C in Cloud, or self-hosted as documented | About $0.10 down to about $0.002 | Low if measured: quote validation and human acceptance stay; needs a held-out set (`corpus/seed.jsonl` has 8 examples) | Manual role form | S plus evaluation |
| 2 | "Describe who you need" to a structured talent search (`alexandria-cloud/src/http/talent.rs:118`) | Turns a sentence into skill ids, levels and a cluster count, then runs the existing search | Search stays structured (`alexandria-cloud/src/http/talent.rs:20`) but is easier to start | C or J; no candidate data is sent | Under $0.002; about a second | Low | Skill picker, as now | S, after 1 |
| 3 | Interview kit from a role (`alexandria-cloud/src/interview_panel.rs`, `alexandria-cloud/web/src/views/InterviewDetailView.vue`) | Drafts criteria and authored follow-ups from the role's requirements when an interview is scheduled | Panels start from more than four defaults; the app already shows authored follow-ups | C, at scheduling time; no candidate data | Under $0.002 | Low; a person edits before sending | Default criteria | S to M |
| 4 | Item-bank import check (`alexandria-cloud/src/item_bank.rs:612`, `alexandria-cloud/web/src/views/ItemBankView.vue`) | Before import: near-duplicate items by embedding; Jev checks "does this item test this skill" and estimates difficulty against the declared 1 to 5; flags ambiguous stems and answers given away by the stem | Catches bad items before a candidate sees them; difficulty is self-declared today | E and J or C, on the administrator's machine or a self-hosted model, because the custody notice promises answers stay with administrators (`alexandria-cloud/src/item_bank.rs:38-40`) | Cents per bank | Medium: answer keys; advisory only, never edits an item | Structural import checks, as now | M |
| 5 | Scorecard synthesis (`alexandria-cloud/web/src/lib/hiring.ts:140`) | Summarises where up to six panelists agree and differ per criterion, quoting their notes | Notes of up to 4,000 characters each are listed one after another today | C with organisation opt-in, or self-hosted | Under $0.001 | High stakes: hiring. Never a recommendation or score; labelled machine-written | Side-by-side grid, as now | M |
| 6 | Cohort report narrative (`alexandria-cloud/src/cohort.rs:41`) | A paragraph from already-suppressed aggregates | Readable report | C; aggregates only | Under $0.001 | Low; Cloud's design defers configurable reporting until a customer asks | Table | S |
| 7 | Relay incident advice (`alexandria-monitoring/observer/src/relay_observations.rs:252`) | Already built on Jev; needs a labelled replay before assist | Operator triage | J | Negligible | Low: counter deltas only | Fixed alerts | S |

### Evaluated and not recommended

| Candidate | Verdict |
|---|---|
| Fit explanations written by a model | Use a template over the structured statuses. Projection refuses anything that reads as a judgement of a person (`alexandria-cloud/src/projection.rs:9-24`) |
| Review-queue summaries or drafted rationales | No. A named human decides and must write the rationale (`alexandria-cloud/src/http/api.rs:902-905`); a drafted one invites rubber-stamping |
| Resume parsing in Cloud | No. Resumes are deliberately not fetched (`alexandria-cloud/docs/ats-integrations.md:58`). The app's own resume bootstrap is covered by app row 2 |
| Notification digests or smart titles | No. Copy is a per-locale template (`src-tauri/src/notifications/copy.rs:31-63`); a model adds a disclosure for little gain |
| Flag explanations for learners | Keep the static, translated text (`src/locales/en/sentinel.json:103`) |
| Switching UI translation to a small model | No. Eight locales of about 4,400 strings cost on the order of ten dollars on the current model (**estimate**); quality in Telugu, Marathi, Bengali and Urdu matters more than the saving. Batch pricing halves it for free |
| Summaries of learner activity records | Defer. Personal data; self-hosted only if a customer asks |
| Docs or support Q&A | Defer. Cloud's assistant endpoint already lets a customer's own assistant read their data |
| Runtime hints in code-editor plugins | Prefer author-written hint ladders (app row 4): offline, free, and nothing to leak during an assessment |

### Where a model must not be used

| Never | Why |
|---|---|
| Issuing, revoking or suspending a credential | Issuer-bound and signed; verification must work offline forever ([enterprise-boundary.md](enterprise-boundary.md)) |
| Pass or fail, or any score a credential rests on | Scores must be re-derivable by anyone from a deterministic grader |
| Deciding an integrity flag | A named human reviewer decides; model output does not enter the composite by default ([sentinel.md](sentinel.md)) |
| Detecting AI-written answers | False positives fall on non-native writers ([ai-chat-spec.md](ai-chat-spec.md) §13A) |
| Anything during an attempt or interview check | The attempt gate; only the consented probe is allowed |
| Governance votes, tallies, taxonomy or prerequisite changes | Jev "does not… change prerequisites, or make governance decisions"; skill ids are never mapped automatically ([jev-integration.md](jev-integration.md)) |
| Ranking or forecasting a candidate | No single ranking number, by construction |
| A child's data to a hosted model | Under 13 is local only |
| Sending private content without a visible choice | No silent embedding, transcription, OCR or reranking calls |

## Top five for the app

**1. Hybrid local search.** Search is the surface every learner touches and it
is the weakest: unranked substring matches, no typo tolerance, English aliases
only. An FTS5 index gives ranking and prefix matching with no model at all, and
a small multilingual embedding model adds meaning and cross-language matches.
Skill vectors can ship with the taxonomy (113 vectors of 384 numbers is under
200 KB); course vectors are computed when a catalog entry arrives. The optional
Jev rerank stays as a third layer for people with a key, and will be needed
less often.

**2. Better recall before "Check with AI".** The Jev check can only judge the
skills the local shortlist hands it, and the shortlist is word overlap. An
embedding shortlist finds "container orchestration" for a Kubernetes skill;
Jev then does what it is good at, classifying relation, level and evidence for
a fraction of a cent. Reviewed multilingual aliases (row 6) lift the purely
offline path too. The UI already exists.

**3. Cheaper, faster chat and tutor.** The lesson tutor resends up to 256 KB of
lesson text on every turn (`src-tauri/src/commands/studio.rs:172`) and the
native adapter sets no cache marker. One
cache breakpoint cuts the repeated input to a tenth of its price and shortens
the wait. Suggesting a small model by default and titling threads
automatically are small additions on the same code path.

**4. Generate once at author time.** Hints, summaries, flashcards, alt text
and quizzes are worth more as course content than as runtime features, because
content reaches learners who are offline, have no key, or are children. Studio
already has roles, review and apply; what it lacks is provider-enforced JSON
and these output kinds.

**5. Captions from the Whisper already shipped.** The speech engine and pack
downloads exist for pronunciation checks, and the Language Lab manifest
declares all five platforms (`plugins/builtin/language-lab/manifest.json`). Pointing
the same engine at lesson audio at publish time fills the captions button and
makes video searchable, with nothing leaving the author's device.

## Top five for Cloud

**1. Job-description reading on a small model.** The pipeline already
constrains the model to a schema, validates every quote, demotes unsupported
requirements and waits for a person. Those controls, not model size, carry the
accuracy. Moving to a small model with the catalogue cached is a constant and a
header change, gated by the existing `corpus eval` command once a held-out set
exists.

**2. Natural-language talent search.** The console avoids free-text search over
people on purpose. Translating a sentence into the structured query keeps that
promise and removes the blank-form problem. It reuses the extraction path and
sends no candidate data.

**3. Interview kits.** A role already lists skills and levels; an interview
starts with four default criteria. Drafting criteria and follow-ups from the
role at scheduling time involves no candidate data and feeds the follow-up
slots the app's interview assistant already reads.

**4. Item-bank import check.** Hosted items are imported with a self-declared
difficulty and structural checks only. A pre-import report (duplicates,
skill alignment, difficulty estimate, ambiguous or leaking stems) improves
measurement quality before anyone is assessed. Because the bank holds answer
keys, it runs locally or on a self-hosted model and never changes an item.

**5. Scorecard synthesis.** The most useful summary in Cloud and the one
needing the most care. It only restates what panelists wrote, cites them, and
gives no recommendation; it is off unless the organisation opts in.

## Shared plumbing

| Need | What exists | What to add |
|---|---|---|
| One provider-agnostic router | `crates/alexandria-ai` (three protocols, endpoint policy, age rules); `crates/alexandria-decisions` for Jev; Cloud's own `alexandria-cloud/src/llm/` | A tier vocabulary (embedding, local, decision, cheap, strong) chosen per task, not per screen. Cloud cannot depend on the AGPL crate ([ai-chat-spec.md](ai-chat-spec.md) §26), so the shared part must be permissively licensed or duplicated |
| Structured output | Cloud JSON schema; Jev typed answers | Schema-enforced output in the app adapters for Studio and practice objects |
| Cache by content hash | Content-addressed chat excerpts (`src-tauri/src/db/ai_chat.sql:55`); translation hash manifest (`scripts/i18n/translate.mjs:45`) | Reuse for embeddings, captions, summaries and decision results within one profile or tenant; provider prompt caching |
| Budget caps and metering | Byte budget per scope per hour in the decisions client; chat records usage per run | Token-based budgets from reported usage; a model-usage kind in Cloud's meter, which has none today (`alexandria-cloud/src/billing.rs:345-350`) |
| Evaluation with golden sets | Offline `evaluate` example that always returns `rollout_approved: false` (`crates/alexandria-decisions/src/evaluation.rs:155`); Cloud `corpus eval` | A held-out, independently labelled set per task and language; search relevance judgements; a rule that no tier change ships without a report |
| Redaction before send | Probe sends only skill text and chosen options; monitoring sends counter deltas only | A shared "what may leave" function per task, test-enforced like the existing deny lists |
| Consent surface | **Optional AI checks** settings, per-task toggles, chat review sheet, guardian approval | One place that lists every feature, its tier and its destination; local tiers need no consent but should say "on this device" |
| Offline fallback | Local results first, model result replaces only if still current | The same pattern for every new feature; never a spinner that waits on a network |
| Provenance labels | `reviewed: false` per locale drives an "unreviewed translation" banner (`src/locales/meta.ts:25-37`) | The same flag on machine-made captions, aliases, hints and summaries |
| Model packs | Speech pack registry with pinned revisions, sizes and hashes (`src-tauri/src/speech/registry.rs`) | Generalise to an embedding pack |

Existing open-source building blocks to prefer over new code: SQLite FTS5
(already used for chat search), `candle` and `tract` (already in the tree), and
for Cloud self-hosting the servers its guide already names (vLLM, llama.cpp,
Ollama). A vector index library is not needed at this scale: a few thousand
384-number vectors compare by brute force in well under a frame (**estimate**).
SQLite vector extensions and Rust embedding crates were not evaluated here.

## Performance: replace and precompute

**A cheaper call replaces a costlier one**

| Today | Replace with | Effect |
|---|---|---|
| Opus-class job-description reading with the catalogue resent each time | Small model, cached catalogue | About 50 times cheaper; faster |
| Network rerank of search results, up to 5 s | Local index and embeddings | Milliseconds, offline, free; Jev only on request |
| Lesson resent on every tutor turn | Prompt cache | Repeated input at a tenth of the price |
| A strong model for every Studio role | Small model for draft, content and quiz roles; strong model for planning and review | Most tokens move to the cheap tier |
| Jev pinned one release behind | Evaluate the current release at the same price | Possible accuracy gain at no cost |
| Translation script, synchronous | Batch | Half price |

**Compute once at author or publish time**

| Artifact | Computed when | Runtime cost for a learner |
|---|---|---|
| Skill vectors and aliases | Taxonomy build | None |
| Course and lesson vectors | Publish, or when a catalog entry arrives | None |
| Captions and transcripts | Publish | None |
| Hints, summaries, flashcards, alt text | Authoring | None |
| Interview kit | Role accepted or interview scheduled | None |
| Item-bank report | Import | None |

## Open decisions for the owner

1. Does Jev stay the decision tier, and should the pin move to the current
   release after an evaluation?
2. Which embedding model, and is it bundled or a download like speech packs?
   Needs a size and speed spike on a low-end phone.
3. Should any app feature ever use a project-held key? Today none does, which
   is why the local and precomputed items rank highest.
4. Which hosted provider is Cloud's default small model, who pays, and is model
   use metered per organisation?
5. Is machine-written text acceptable anywhere in hiring (scorecard synthesis),
   and under what label?
6. Captions: author-time only, or may learners generate them locally?
7. Who labels the held-out sets that every tier change depends on?
8. Licence and home of the shared router code, given Cloud vendors only
   permissively licensed crates.

## Not verified

- Whether Jev bills shared `state` once per request or once per question; its
  latency; TypeSafe's data-retention and training terms. None is on the pages
  read.
- Context windows and structured-output support for the Gemini Flash-Lite and
  OpenAI nano and mini models; hosted embedding dimensions.
- File sizes and memory for EmbeddingGemma and `multilingual-e5-small`, and
  whether either loads through `candle` or `tract` on all five platforms.
- Every figure marked **estimate**, including all per-use costs, which rest on
  the token assumptions stated above and exclude thinking tokens.
- Accuracy of any small model on these tasks. No model was called.
