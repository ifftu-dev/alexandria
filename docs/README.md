# Alexandria docs

Start with the [project README](../README.md) for what Alexandria is and the quick start. Every page below opens with a `Status:` line; [CONTRIBUTING.md](../CONTRIBUTING.md#documentation) explains the values.

## Use it

| Doc | What it covers |
|---|---|
| [user-guide.md](user-guide.md) | Onboarding, switching users, where your data lives |
| [jev-integration.md](jev-integration.md) | Turning on the optional AI checks |
| [demo/](demo/setup.md) | The assessment → credential → Cloud demo: [setup](demo/setup.md), [runbook](demo/runbook.md), [presenter notes](demo/presenter-notes.md) |

## Build and release it

| Doc | What it covers |
|---|---|
| [building.md](building.md) | Requirements, prerequisites, desktop dev and builds, optional Cardano setup |
| [building-mobile.md](building-mobile.md) | iOS and Android builds |
| [../cli/README.md](../cli/README.md) | The `alexandria` developer CLI |
| [store-review-notes.md](store-review-notes.md) | What to send app store reviewers: how to open every workspace |
| [releasing.md](releasing.md) | CI/CD workflows, cutting a release, required secrets |
| [desktop-ui-validation.md](desktop-ui-validation.md) | Automated and native-package checks for desktop UI changes |
| [project-structure.md](project-structure.md) | Where the code lives |

## Understand it

| Doc | What it covers |
|---|---|
| [vision.md](vision.md) | Why Alexandria exists |
| [../GLOSSARY.md](../GLOSSARY.md) | The app's domain vocabulary (trust profiles, verification rungs, coverage statements, credential trust, learning standards) |
| [architecture.md](architecture.md) | How the pieces fit together |
| [protocol-specification.md](protocol-specification.md) | Wire protocols, gossip topics, credential formats |
| [skills-and-reputation.md](skills-and-reputation.md) | Taxonomy, assessments, credentials, reputation |
| [network-profiles.md](network-profiles.md) | Bundled network profiles and trust roots |
| [multi-user-profiles.md](multi-user-profiles.md) | Several users on one device |
| [settings.md](settings.md) | Synced and device-local settings |
| [database-schema.md](database-schema.md) | Per-profile SQLite tables |
| [plugins.md](plugins.md) | Community plugins and graders |
| [learning-standards-conformance.md](learning-standards-conformance.md) | What Alexandria claims about SCORM, cmi5 and xAPI, with evidence and gaps |
| [sentinel.md](sentinel.md) | Assessment and interview integrity |
| [interview-assistant.md](interview-assistant.md) | In-app interview support |
| [enterprise-boundary.md](enterprise-boundary.md) | How the commercial Enterprise Edition sits outside this AGPL app |
| [personhood-lab.md](personhood-lab.md) | Experimental proof-of-personhood |
| [username-registry.md](username-registry.md) | DHT usernames and relay receipts |
| [stake-pubkey-registry.md](stake-pubkey-registry.md) | Stake-address → public-key registry |
| [deeplink/README.md](deeplink/README.md) | Shared links that open straight into the app |

## Operate it

| Doc | What it covers |
|---|---|
| [default-network-genesis.md](default-network-genesis.md) | The preprod demo's single-operator governance genesis |
| [stake-pubkey-registry-runbook.md](stake-pubkey-registry-runbook.md) | Pre-launch registry ceremony |
| [sentinel-runbook.md](sentinel-runbook.md) | Retraining or rolling back the bundled paste classifier |
| [sentinel-corpus-runbook.md](sentinel-corpus-runbook.md) | Red-team and consented clean sessions, the offline evaluator and signal certification |

## Specs and proposals

Open work, tracked as described in [agents/issue-tracker.md](agents/issue-tracker.md).

| Doc | What it covers |
|---|---|
| [ai-chat-spec.md](ai-chat-spec.md) | AI chat and tutoring |
| [app-size-and-background-spec.md](app-size-and-background-spec.md) | Demo videos that download when played, features that rest when unused, and size limits in CI, with [tickets](app-size-and-background/) |
| [assessment-hardening-spec.md](assessment-hardening-spec.md) | Answer custody, hosted item banks and attempts, the companion level, probes against a fixed clock, with [tickets](assessment-hardening/) |
| [copying-checks-spec.md](copying-checks-spec.md) | Licences and sources for courses, matching passages in courses and submissions, and reports |
| [course-access-spec.md](course-access-spec.md) | Private courses for organisations, co-instructors and teaching assistants, and sharing public courses within limits each learner sets |
| [credential-trust-spec.md](credential-trust-spec.md) | Checkable attestation evidence, provenance-based scoring and organisation-issued credentials |
| [interviews-visual-pass-spec.md](interviews-visual-pass-spec.md) | One call layout for interviewers, panelists, candidates and tutoring on desktop and phone, a lobby, the scorecard and the candidate's Interviews page |
| [learning-standards-spec.md](learning-standards-spec.md) | Playing SCORM and cmi5 packages, xAPI learning records and the hosted record store, with [tickets](learning-standards/) |
| [personhood-trust-proposal.md](personhood-trust-proposal.md) | Personhood issuer trust and account binding |
| [phone-chrome-spec.md](phone-chrome-spec.md) | Smaller app bars on phones, a reading mode in lessons, resuming where you stopped |
| [plugin-store-spec.md](plugin-store-spec.md) | A free store of reviewed community plugins |
| [relay-transport-hint-spec.md](relay-transport-hint-spec.md) | Which transports each relay in the network profile serves, so the app, relays and monitoring dial only those, with [tickets](relay-transport-hint/) |
| [research-and-peer-review-spec.md](research-and-peer-review-spec.md) | Publishing papers, named journals with public reviews, and reviewing papers hosted elsewhere, free for everyone |
| [offline-courses-spec.md](offline-courses-spec.md) | Keeping a whole course on a device, saving it to a file and opening it without internet |
| [search-history-spec.md](search-history-spec.md) | Remembering past searches on this device, with removal one by one or all at once |
| [sentinel-federation.md](sentinel-federation.md) | Federated Sentinel threat model and privacy budget |
| [sentinel-trust-profiles-spec.md](sentinel-trust-profiles-spec.md) | Sentinel trust profiles, verification rungs and measured signals, with [tickets](sentinel-trust-profiles/) |
| [talent-opportunities-spec.md](talent-opportunities-spec.md) | The candidate's side of hiring: opportunity links and goals, applying and sharing, messages and feedback, app-only interviews, the candidate's own transcript, replay and learning plan |
| [small-models-spec.md](small-models-spec.md) | On-device search, cheaper job-description reading in Cloud, cached tutor replies and author-time drafts in Studio |
| [studio-spec.md](studio-spec.md) | Narrated lesson videos, tutorials, assessments that use plugins, captions from speech and credit for AI, with [tickets](studio/) |
| [window-drag-regions-spec.md](window-drag-regions-spec.md) | One strip at the top of the window is the only place it drags from, on every screen |
| [workspaces-spec.md](workspaces-spec.md) | Learn for everyone, with Teach, Family and Hiring as built-in workspaces people add, with [tickets](workspaces/) |
| [upstream/](upstream/) | Bug reports drafted for upstream crates, not yet filed |

## Research

Background reading behind specs and decisions. Each note records what was read and when; none of them is a commitment to build.

| Doc | What it covers |
|---|---|
| [window-drag-regions-research.md](window-drag-regions-research.md) | Where the desktop window drags from, and what each platform expects |
| [mobile-chrome-research.md](mobile-chrome-research.md) | How much of a phone screen the app's bars take, and how learners move through course content |
| [search-history-research.md](search-history-research.md) | Remembering past searches, and the controls for removing them |
| [cheap-model-use-cases-research.md](cheap-model-use-cases-research.md) | Where small hosted models and on-device models could help in the app and Cloud |
| [interviews-visual-pass-research.md](interviews-visual-pass-research.md) | Every interview screen for both roles, on desktop and phone, with a proposed layout |
| [motion-design-research.md](motion-design-research.md) | Motion and animation references |
| [skill-graph-ui-research.md](skill-graph-ui-research.md), [skill-graph-visual-research.md](skill-graph-visual-research.md) | Graph interfaces and visual references for the skill graph |
| [blacksmith-ci-research.md](blacksmith-ci-research.md), [ci-runner-alternatives-research.md](ci-runner-alternatives-research.md) | CI runner fit, cost and alternatives |
| [blockfrost-dependency-research.md](blockfrost-dependency-research.md) | Superseded research snapshot on removing the Blockfrost dependency (now replaced by keyless `chain_providers`, local `uplc` evaluation, and N2N relay submission) |
| [node2shell-http2shell-research.md](node2shell-http2shell-research.md) | Node2Shell and HTTP2Shell, with repository recommendations |

## Decisions and audits

- [adr/](adr/README.md): architecture decisions, including the cross-repo ones.
- [audits/](audits/): [security](audits/security-2026.md), [performance](audits/performance-2026.md), [monorepo security index](audits/monorepo-security-2026-08.md), [docs](audits/docs-2026-10.md).

## Removed docs

Finished plans were deleted on 2026-10-27; their decisions live in the ADRs. Read any of them with `git show <commit>:docs/<name>.md`.

| Doc | Last commit | Now covered by |
|---|---|---|
| `assessment-remediation-plan.md` | `bc776f72` | ADRs 0001–0003 |
| `rebuild-execution-plan.md` | `bd8a9714` | ADRs 0001–0004 |
| `instructor-studio-mcp-plan.md` | `254e2dc9` | `crates/alexandria-mcp` |
| `vc-migration.md` | `fcfc047a` | [ADR 0001](adr/0001-vc-first-credentials.md) |
| `headless-dependency-map.md` | `564ffa82` | [ADR 0004](adr/0004-tauri-free-runtime-crate-boundary.md) |
| `sentinel-gaze.md`, `sentinel-adversarial-priors.md` | `92074c69` | [sentinel.md](sentinel.md) |
| `push-notifications-rfc.md` | `c9ed7d5f` | Superseded by the FCM notifications work |
| `could-do.md` | `505237a5` | — |
