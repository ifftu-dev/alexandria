# Small models, wave 1

Status: draft
Updated: 2026-12-05
Triage: ready-for-agent
Repos: alexandria, alexandria-cloud, alexandria-monitoring

Four uses of small, cheap or on-device models that make the app and Alexandria Cloud more accurate, faster and cheaper to run, without letting a model grade, rank or decide anything. The evidence, prices and the full inventory this wave was chosen from are in [cheap-model-use-cases-research.md](cheap-model-use-cases-research.md). The rules every AI surface already follows are in [ai-chat-spec.md](ai-chat-spec.md) and [jev-integration.md](jev-integration.md).

## Problem Statement

- **Search finds only what you type exactly.** The search palette matches substrings and does not rank. A learner who types "cyber secrity", uses a synonym, or searches in Hindi for a course catalogued in English gets nothing useful. The optional relevance check helps only people who have added a provider key, and it cannot find results the local search never returned.
- **Reading a job description in Cloud costs far more than the task needs.** The reader uses the strongest hosted model and sends the whole skill catalogue with every request. The task is extraction into a closed taxonomy under a schema, with every quote checked and a person accepting the result; Cloud's own self-hosting guide says a small model handles it.
- **Every tutor reply pays for the whole lesson again.** The lesson text and instructions are sent in full on each turn, so a long conversation about one lesson is slow to start and costs the key's owner more than it should. Chat threads keep a placeholder name until someone renames them by hand.
- **Authors write every quiz, hint, summary and image description by hand.** Studio can draft lessons, but not the small supporting pieces that help learners most, and what a learner needs at study time (a hint, a summary, a description of a diagram) is not there unless the author typed it.
- **Most learners have no provider key.** Anything that needs a hosted model at study time reaches few of them, and none of the children. Improvements that reach everyone run on the device or are made once by the author.

## Solution

Wave 1 has four parts. Each ships on its own and none depends on another.

1. **Search that understands, on the device.** The palette finds the right skill, course or classroom through typos, synonyms and other languages. A small multilingual model is downloaded once as a pack; after that search works offline, costs nothing and sends nothing anywhere. Results that came from it carry an "On this device" marker. Until the pack is present, and whenever it cannot be used, search behaves as it does today.
2. **Job-description reading on a small model, in Cloud.** The same pipeline (schema, quote checks, human acceptance) runs on a small model with the skill catalogue cached between requests. It becomes the default only after it matches the current model on a labelled set. Each organisation's use is metered and capped, every request has a deadline, and the console shows a clear result when the model cannot be reached.
3. **Cheaper, faster tutor and chat.** The lesson and instructions are cached with the provider where the provider supports it, so later turns in a conversation start faster and cost a fraction. Connection setup suggests a small model. Threads name themselves after the first exchange.
4. **Author's helper in Studio.** While writing a lesson an author can ask for a draft quiz, a hint ladder, a summary with key terms, flashcards and image descriptions. Each draft is labelled machine-made, and nothing reaches the course until the author approves it. Learners get the result as ordinary course content: offline, with no key, at any age.

Across all four: hosted features in the app use the person's own connection and key, never one the project pays for. The interface never names the provider behind **Optional AI checks**.

## User Stories

1. As a learner, I want search to find a skill when I misspell it, so that a typo does not look like an empty catalogue.
2. As a learner, I want search to match what I mean ("container orchestration" finding a Kubernetes skill), so that I do not have to guess the catalogue's wording.
3. As a learner searching in Hindi, I want to find courses and skills named in English, and the other way round, so that the language I think in is not a barrier.
4. As a learner, I want the best match first, so that I can press Enter without reading the whole list.
5. As a learner, I want to see when the palette corrected my query ("Showing results for cybersecurity"), so that I understand why these results appeared.
6. As a learner, I want an "On this device" marker on smarter search, so that I know my query went nowhere.
7. As a learner offline, I want smarter search to work with no connection, so that a train or a village with no signal changes nothing.
8. As a learner offline who has not downloaded the pack, I want today's search to keep working, so that I am never left with a spinner.
9. As a learner on a metered connection, I want to see the pack's size before it downloads, so that I choose when to spend the data.
10. As a learner with a small phone, I want the pack kept out of the installer and removable in Settings, so that storage stays mine to manage.
11. As a learner, I want search to stay instant while the pack loads or a course is being indexed, so that the palette never feels slower than before.
12. As a learner, I want a failed or damaged pack to fall back silently to ordinary search, so that I never see an error for something I did not ask for.
13. As a learner with a provider key, I want the optional relevance check to stay available on top of local results, so that nothing I rely on is taken away.
14. As a child under 13, I want the same smarter search as everyone, so that being young does not mean a worse app.
15. As a child under 13, I want nothing I type to be sent to a hosted model, so that the promise made to my guardian holds.
16. As a learner aged 13 to 17, I want hosted tutor and chat to follow the approvals my guardian already gave, so that cheaper models change the price and not the rules.
17. As a guardian, I want new features to add no new destination for my child's data, so that what I approved is still the whole picture.
18. As a guardian, I want to keep seeing only a connection's name, endpoint and model, so that cheaper models do not widen what is visible about my child's chats.
19. As a learner using the lesson tutor, I want later replies in a conversation to start faster, so that asking a follow-up feels like talking.
20. As a learner paying for my own key, I want the lesson sent once and reused, so that a long study session does not cost twenty times one question.
21. As a learner, I want to see when a reply used cached lesson text in the usage line, so that the lower cost is something I can check.
22. As a learner whose provider has no caching, I want the tutor to behave exactly as before, so that the improvement never becomes a requirement.
23. As a learner setting up a connection, I want a small model suggested for everyday tutoring, so that I do not pick the most expensive one by accident.
24. As a learner, I want the suggestion to leave an existing model choice alone, so that my settings do not change behind my back.
25. As a learner, I want each chat thread to name itself after the first exchange, so that I can find it again in history.
26. As a learner, I want a title I typed never to be replaced, so that automatic names stay a convenience.
27. As a learner, I want to switch automatic titles off, so that no extra request is made with my key unless I want it.
28. As a learner in an assessment attempt, I want none of these hosted features to run, so that the attempt gate means the same thing everywhere.
29. As a course author in Studio, I want a draft quiz for the lesson I am writing, so that I start from something and correct it.
30. As a course author, I want a three-step hint ladder for a practice item, so that learners who are stuck get a nudge before the answer.
31. As a course author, I want a draft summary with key terms, and flashcards, so that revision material exists for every lesson.
32. As a course author, I want a draft description for each image, so that learners using a screen reader are not left out.
33. As a course author, I want every draft marked machine-made until I approve it, so that I can tell at a glance what I have and have not checked.
34. As a course author, I want Keep, Edit and Discard on each draft, so that nothing enters my course without a decision from me.
35. As a course author, I want drafts made with my own connection and only when I ask, so that I know what was sent, where, and what it cost.
36. As a course author with a model on my own machine or network, I want the same drafts from it, so that I can work with no hosted provider at all.
37. As a course author, I want a malformed draft to fail cleanly with my lesson untouched, so that a bad model reply never damages my work.
38. As a learner of that course, I want hints, summaries and image descriptions to arrive as part of the lesson, so that I get them offline and without a key.
39. As a recruiter in Cloud, I want a job description read in a couple of seconds, so that drafting a role does not break my flow.
40. As a recruiter, I want every drafted requirement to keep its quoted passage and to wait for my acceptance, so that a cheaper model changes the speed and not who decides.
41. As a recruiter, I want a plain message and the manual role form when the reader is unavailable or over its limit, so that I can still post the role.
42. As an organisation admin in Cloud, I want to see how much job-description reading my organisation used this month, so that the limit is not a surprise.
43. As an organisation admin, I want my organisation's documents sent only to the model my deployment names, so that a model change is never a quiet change of destination.
44. As a Cloud operator, I want the default model to change only after a written comparison on labelled data, so that a saving is never bought with worse role drafts.
45. As a Cloud operator, I want a monthly cap per organisation and a deadline on every model call, so that one tenant or one slow provider cannot run up the bill or hold requests open.
46. As a Cloud operator, I want usage records to hold counts and never document text, so that metering does not become a second copy of customer documents.
47. As a Cloud operator, I want to set the model for my deployment and see which model produced each stored reading, so that I can roll back and compare.
48. As a self-hoster, I want the self-hosted-only setting to keep the hosted reader unreachable, so that the new default cannot send my customers' documents anywhere.
49. As a self-hoster, I want the same evaluation command to score my own model on the same labelled set, so that the numbers sit side by side.
50. As a self-hoster, I want the meter and deadline to work with my own model server, so that I get the same protection from a slow or runaway server.
51. As a hiring manager, I want no model-written summary, score or ranking of a candidate, so that judgements about people stay with named people.
52. As a maintainer, I want one list that says, for each task, which tier it uses and what may leave the device, so that a new feature cannot widen disclosure without a failing test.

## Implementation Decisions

### Shared

- **Tier per task.** Five tiers: embedding (on device), local (a small model on the device or the person's own network), decision (Jev: typed choice, score and yes/no answers), cheap (a small hosted generative model) and strong. One table lists every model-using task with its tier, who holds the key, and what it may send. A screen asks for a task and never picks a model.
- **Where shared code lives.** The tier names and the task table sit in the permissively licensed, I/O-free contracts crate that Cloud already vendors. Cloud never depends on the AGPL `alexandria-ai` crate. Ranking and index logic for search is Tauri-free and sits behind the runtime crate boundary of [ADR 0004](adr/0004-tauri-free-runtime-crate-boundary.md), beside the existing lexical skill matcher; pack download and file checks stay in the app.
- **What may leave.** Each task has one function that builds its outgoing payload, and that function is the only way to build it. Tests fail when a field is added without a deliberate decision. Embedding-tier tasks send nothing.
- **Keys.** Hosted features in the app use the person's own connection and key. No project-held key exists in the app. In Cloud the operator's key pays.
- **Age rules are unchanged.** Under 13: on-device or own-network models only; no hosted call of any kind. Hosted connections for a learner aged 13 to 17 follow the existing guardian approval per endpoint and vendor age floors. On-device search needs no approval at any age.
- **Attempt gate is unchanged.** Tutor caching, titles and Studio drafts are AI assistance and are refused during an assessment attempt or interview check by the one existing gate. On-device search is not a model call to anyone and adds no new gate.
- **Content-hash cache.** Vectors, drafts and decision results are keyed by the hash of their input plus the model or pack revision, inside one profile or one Cloud tenant. Nothing is cached across profiles or tenants.
- **Provenance label.** Machine-made text carries a reviewed flag, the same idea as the unreviewed-translation flag on locales. It shows as "Machine-made · review" until a person approves the text.
- **Local first.** Every feature has a result that stands without a model. A model result replaces a local one only if it is still current; no screen waits on a network.
- **Jev stays the decision tier.** The pin moves from 1.13 to 1.14 once the decisions crate's contract tests and offline evaluator pass against 1.14 responses. The crate still rejects a reply that names any other model, so the vendored copies in Cloud and monitoring move in the same coordinated change. Task approvals for assist do not change. Interface copy stays **Optional AI checks**, **AI provider API key** and **Check with AI**.
- **Hiring boundary.** In anything that touches hiring, machine-written text appears only as suggestions a person picks. No scorecard summaries and no candidate ranking.

### (a) On-device search

- **Spike first.** No product code for (a) lands before a spike report. The research did not verify pack size, memory use, or whether any candidate loads on all five platforms. The spike must answer:
  1. Which checkpoint: a multilingual model under a permissive licence that allows shipping it as a pack and covers all nine app languages. English-only models are out.
  2. Size on disk and memory at load, per quantisation.
  3. Whether it loads and runs through an inference runtime already in the tree (candle or tract) on macOS, Windows, Linux, iOS and Android, with no new native dependency.
  4. Time to load cold, and time to embed one query, on a low-end phone.
  5. Vector width, and whether shortened vectors keep enough quality.
  6. Quality against a relevance judgement set in each app language (typos, synonyms, cross-language queries), compared with keyword search alone.
  7. Whether skill vectors computed at build time agree closely enough with query vectors computed on each platform to be shipped ready-made.
  8. Time, battery and heat to index a catalogue of realistic size on a phone, and when indexing should run.
  9. Where the pack is hosted, at which pinned revision, and how the download behaves on a metered connection.
- **Ship rule.** The pack ships only if it works on all five platforms. If no candidate does, the result goes back to the owner; the keyword layer below can still ship alone.
- **Pack.** The speech-pack registry is generalised so a pack is "a named set of files at a pinned revision with exact sizes and hashes", used by both speech and search. A file with the wrong size or hash is rejected; a failed download leaves nothing behind. The pack is not in the installer. It is offered once in the palette with its size, listed in Settings, and removable there.
- **Layers and fallback.** Results are built in three layers: meaning (vectors from the pack), keywords (a local full-text index with ranking and prefix matching, the same SQLite feature that powers chat thread search), and today's substring matching. Missing, loading, corrupt or wrong-revision pack: the palette uses the lower layers and shows no error. The optional relevance check for people with a key stays as a separate step on request.
- **Vectors.** Skill vectors may ship ready-made beside the taxonomy, keyed by the taxonomy digest and the pack revision; they are not part of the digest. Course and classroom vectors are computed on the device when an entry arrives or changes, off the typing path, and stored in the encrypted profile database. Comparison is brute force; no vector index library.
- **Palette.** Results from the meaning layer show an "On this device" marker. A corrected query is shown above the results. Typing is never blocked by loading or indexing. First surface is the search palette; skill pickers and the catalogue can adopt the same module later.

### (b) Job-description reading in Cloud

- **Same pipeline.** Schema-constrained extraction with skill ids limited to the active taxonomy, quote validation, demotion of unsupported requirements, the optional Jev check, and acceptance by a person all stay as they are.
- **Model.** The candidate default is a current small hosted model (Claude Haiku 5.5 class). The current model stays the default until the evaluation below is approved. The model is a deployment setting, and each stored reading records the model that produced it.
- **Prompt caching.** Instructions and the skill catalogue form a stable prefix marked for provider caching; the document comes after it. The prefix changes only when the active taxonomy changes. For a self-hosted model server nothing extra is sent.
- **Evaluation gate.** A held-out set of about 50 job descriptions, labelled to Cloud's labelling guide and Bloom rubric, drafted by the implementer and reviewed by the owner. Public or purpose-written descriptions only; no customer documents. The existing corpus evaluator scores the current model and the candidate on the same set. Margins for skill recall, precision, level error and overstatement, quote validity and schema failures are written down before the run. The owner approves the switch from the report. Languages the set does not cover stay on the current model.
- **Meter.** Each reading writes one usage record with its own usage kind: organisation, model, input, cached and output token counts as reported by the provider, and outcome. Counts only; never document text, keys or candidate identities. The meter stays append-only. Model use is not put on customer invoices in this wave.
- **Cap.** A monthly allowance per organisation, with a deployment default and a per-organisation override set by the operator. It is enforced from stored records, so it holds across processes and restarts. The console shows use against the allowance.
- **Deadlines.** Every model call has a connection deadline and a total deadline, and each organisation has a limit on calls in flight. Inference is not retried automatically.
- **Defined results.** One stable result per case, each with console copy and the manual role form still available: reading not configured; model unreachable or timed out; allowance reached; model refused; reply failed the schema. Cloud's contract page lists the same cases in the same words as the endpoint.
- **Self-hosting.** The self-hosted-only setting keeps the hosted reader unreachable whatever the default model is. Meter, cap and deadlines apply to a self-hosted server too.

### (c) Tutor and chat

- **Caching.** For providers that support prompt caching, the adapter marks the instructions and lesson text as a cacheable prefix; thread history and the new question follow. Same data, same destination, same review of what is sent. Providers without caching get the request they get today.
- **Usage.** Cached-input counts are read where the provider reports them and shown in the existing usage line. No figure is invented when none is reported.
- **Suggested model.** When a connection's model list contains a small model, setup suggests it for tutoring and chat. An existing choice is never changed.
- **Titles.** After the first completed exchange the thread gets a short title from one extra request on the same connection, built from that exchange only. A title the person typed is never replaced. The request follows the same age rules and attempt gate as the chat itself, is skipped on failure with no message, and can be switched off in chat settings (on by default).

### (d) Studio drafts

- **Kinds.** Quiz, three-step hint ladder, summary with key terms, flashcards, image descriptions.
- **When and with what.** Only when the author asks, with the author's own connection, hosted or on their own machine or network. No draft request is made for a learner, and no hosted call is made without the author seeing the destination first.
- **Structured output.** The adapters ask the provider to enforce the output schema where it can, and always validate the reply locally. A reply that fails validation is discarded and the lesson is untouched.
- **Review.** Each draft goes through Studio's existing review-and-apply step with Keep, Edit and Discard, and is labelled machine-made until approved. Only approved content can be published.
- **Result.** Approved drafts are ordinary course content: they travel with the course and need no model on the learner's device.

### Cost (US dollars per use; estimates from provider price pages read 2026-12-05)

| Use | Today | Proposed |
|---|---|---|
| Reading a job description (Cloud) | about $0.10 | about $0.002 on a small model; about $0.0013 with the catalogue cached |
| One tutor reply about a lesson (app, person's key) | about $0.021 on a mid-tier model with the lesson resent | about $0.001 on a small model; about $0.0003 with the lesson cached |
| A search (app) | $0, unranked; about $0.0003 for the optional relevance check | $0, on device |
| Drafts for one lesson (Studio, author's key) | written by hand | about $0.001 to $0.003 on a small model; $0 on a local model |

Assumptions: about 10,000 input and 2,000 output tokens for a job description; a 20 KB lesson and a 500-token answer for a tutor reply. Accuracy on these tasks has not been measured; that is what the evaluation gates are for.

### Where a model is never used

- Issuing, revoking or suspending a credential.
- Pass or fail, or any score a credential rests on.
- Deciding an integrity flag, or detecting AI-written answers.
- Anything during an assessment attempt or interview check (the consented generated probe is the one existing exception).
- Governance votes and tallies, and taxonomy or prerequisite changes.
- Ranking or forecasting a candidate.
- A child's data to a hosted model.
- Sending private content without a visible choice.

## Testing Decisions

A good test here checks what a person or an operator can observe (a result list, a stored usage record, an outgoing payload, a refusal) and not which function ran. Model quality is never asserted in a unit test.

- **Offline evaluation is the gate, and it produces a report.** Cloud's corpus evaluator scores the current and candidate models on the labelled job-description set. Search has a relevance judgement set per app language, scored for the keyword layer alone and with the pack. The Jev pin change runs the decisions crate's offline evaluator on saved 1.14 responses. No tier or model change ships without its report. Prior art: Cloud's corpus `eval` command and labelling guide; the decisions crate's offline evaluator and manifest.
- **Cloud HTTP integration tests** (the existing suite against Postgres) with a new stub model server that speaks the OpenAI-compatible endpoint Cloud already supports and can be told to answer, stall, refuse or return a malformed reply. Cases: deadline reached; allowance reached, including across two server instances; one usage record per reading with counts and no document text; each defined result and its status; self-hosted-only never reaching the hosted reader; the stored reading naming its model. Prior art: the `learning_contract` suite for extraction binding, the subscription and billing tests for meter behaviour, and the mock identity provider binary as a stand-in external service.
- **Rust tests in the app** at the command boundary, with an in-memory database and migrations. Pack registry: missing, truncated, wrong-hash and wrong-revision packs all fall back to the lower search layers; a failed download leaves nothing behind; every registry address is pinned. Prior art: the speech pack tests (size or digest mismatch fails closed, failed download leaves nothing, pinned revisions). Age rules: under 13 reaches no hosted call for titles, drafts or caching; 13 to 17 follows guardian approval. Prior art: the existing age-band tests for model connections and for the optional checks. "What may leave": one test per task that pins the payload's fields, in the style of the existing invariants that keep guardian tables out of device sync and private fields out of the published profile. Adapter tests: the cache marker is present for supporting providers and absent otherwise; cached usage is read; a typed title is never overwritten; titles and drafts are refused during an attempt.
- **Vitest** for the palette composable, extending its existing suite: with the pack (meaning results, marker, corrected query) and without it (today's behaviour, no error).
- **Desktop UI suite** (Chromium and WebKit, production components over a stubbed backend): the palette marker and corrected-query line in light and dark, at desktop and phone width; the Studio draft review panel with its machine-made label and Keep, Edit and Discard, including keyboard use. Prior art: the existing chat and course-editor fixtures.
- **Not automated:** pack load, speed and heat on real devices. The spike report and the device checklist cover them.

## Out of Scope

Wave 2, wanted but later:

- **Captions and searchable transcripts**, made on the author's device at publish time and labelled machine-made. Later because it adds a publish step and a caption format to courses.
- **Plain-words talent search** in Cloud. Later because it reuses the reading path that (b) has to prove first.
- **Interview kit** drafted from a role. Later because it belongs with the interview screens, which are being reworked separately.

Held, with no date:

- **Scorecard synthesis.** It summarises people's judgements of a candidate, which is on the wrong side of the hiring boundary above.
- **Item-bank pre-import check.** It reads answer keys, which the custody notice says stay with administrators.

Also out:

- An embedding shortlist before **Check with AI**, reviewed skill aliases in every language, and ranked course suggestions. They build on (a) and follow once it has shipped.
- Any project-paid key in the app, any hosted feature for learners under 13, and learner-side generation of drafts or captions.
- Putting model use on customer invoices.
- Translating the interface with a smaller model, and every item in the research's "not recommended" list.

## Further Notes

- Prices, model names and limits were read on 2026-12-05 and change often. Read them again before each part starts.
- Three steps need the owner: approving the spike report for (a), reviewing the labelled job-description set for (b), and approving each switch report. The rest is ready for an agent.
- The labelled set and the relevance judgement set must not be used to tune prompts or thresholds; a separate development split exists for that.
- The terms "tier", "pack" and "machine-made" are used here in the plain senses given above. If they stay, they belong in the glossary.
- Search history, and what the palette records, is a separate spec. This one changes how results are found, not what is remembered.
- The monitoring service vendors the decisions crate as well, so its copy moves with the Jev pin.
