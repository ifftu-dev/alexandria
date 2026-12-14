# Alexandria: Free Knowledge, Verified Skills, No Gatekeepers

Status: live
Updated: 2026-12-14

> **What this document is:** the destination, not a description of the
> software as it stands. It argues for what Alexandria is trying to be and
> why that is worth doing. Much of what follows is written in the present
> tense because it reads better that way, and a reader is entitled to know
> that the present tense here is rhetorical.
>
> For what actually runs today, and what does not, see the
> [README](../README.md) — which is kept honest about the difference — and
> the *Honest limits* section of the technology page on the website. Where
> this document and the README disagree about whether something exists, the
> README is right.

## A vision for public-interest education infrastructure

---

## The Problem

Among all the resources available on Earth, none are as powerful — or as impactful — as human potential. Our collective survival and advancement depend entirely on how we nurture and empower each other.

Yet access to quality education remains one of the most unevenly distributed resources on the planet. Economic inequality gates who can learn, where they can learn, and whether that learning is recognised. Degrees from prestigious institutions open doors that raw ability alone cannot. Resumes reward pedigree over proof. And the systems meant to democratise knowledge — from MOOCs to open courseware — still ultimately funnel learners toward credentials they must pay for, controlled by institutions they must trust.

The core issue is not a lack of content. It is that the infrastructure for recognising and verifying what people know remains centralised, opaque, and exclusionary.

Even well-intentioned platforms reproduce this dependency. Any education system that relies on servers — hosted databases, cloud APIs, institutional backends — inherits a single point of failure and an implicit trust assumption. Someone runs the infrastructure. Someone pays for hosting. Someone can shut it down.

---

## What Alexandria Does

Alexandria is a free, open-source, decentralized learning application that runs as a native desktop and mobile app. Every user runs a full node — a single binary that contains the entire platform: database, content store, peer-to-peer networking, wallet, and user interface. There is no application server, no Docker container, and no external database: nothing holds your data but your own device. Relays exist to help peers find each other and traverse NAT, but they store no application state and cannot read the traffic they forward.

The application runs on macOS, Linux, Windows, iOS, and Android. It provides courses, assessments, classrooms, live tutoring, and APIs — all distributed through a peer-to-peer network (libp2p) so that no single organisation controls access.

But content delivery is only the beginning. Alexandria's real contribution is what happens after someone learns.

### Skills Replace Resumes

Traditional resumes are proxy documents. They summarise claims about education and experience but provide no verifiable evidence of what someone can actually do. Alexandria replaces this with **verifiable, skill-based credentials** — W3C Verifiable Credentials secured with dual classical and post-quantum proofs (`eddsa-jcs-2022` and `mldsa65-jcs-2024`) under a `did:peer:4` identity, stored locally on the learner's device, optionally anchored via hash-only receipts on Cardano or OpenTimestamps, and independently verifiable by anyone without relying on the platform.

When a learner demonstrates proficiency (through assessments, projects, and peer-attested evidence), they earn a **Verifiable Credential**: a cryptographic credential that records exactly what they know, at what Bloom's taxonomy level, backed by weighted evidence with confidence scores.

### Reputation Is Earned, Not Declared

Instructors, assessors, and content authors are intended to build reputation not by self-promotion but through the **verifiable outcomes of their learners** — scoped to a specific skill and proficiency level and exposed as a distribution (median, quartiles, variance, and distinct-counterparty confidence) rather than a single global score.

Today, the live engine computes `instructor` and `learner` reputation directly from verified Verifiable Credentials (`assessor`, `author`, and `mentor` are reserved for future pipelines): instructor rows aggregate the scores an issuer awards to distinct learners, and learner rows summarize verified skill credentials alongside the weighted §14 derived skill state. Expertise stays granular, evidence-based, and transparent. Reputation snapshots are self-issued `DerivedCredential` VCs whose hashes can be anchored on Cardano via metadata label `1697` for independent verification (the earlier CIP-68 soulbound token minting path is retired).

### Assessment Integrity Is Built In

The Sentinel anti-cheat system monitors assessment integrity through multi-signal behavioral fingerprinting, native environment probes, and optional platform attestation (`device_attested` via App Attest / Play Integrity or `companion_attested` via a paired phone camera). Core on-device signals run in Rust (`src-tauri/src/sentinel/`):

| Signal | Implementation |
|---|---|
| Keystroke autoencoder | Rust + `candle`, per-user, trained on-device (`keystroke_ae.rs`) |
| Mouse-trajectory CNN | Rust + `candle`, reservoir-style (`mouse_cnn.rs`) |
| Paste / typing-bot classifier | Rust, frozen ONNX via `tract` (`paste_classifier.rs`, `features.rs`) |
| Face detection & liveness | Rust, YuNet (dynamic frame resolution padded to a multiple of 32) and MiniFASNetV2 ONNX via `tract` (`face_detect.rs`, `liveness.rs`) |
| Gaze / second-device detection | Rust, head-pose proxies + per-user calibration MLP (`gaze.rs`) |
| Native environment & interview probes | Rust platform APIs for frontmost app, global hotkeys, hidden overlays, process watchlists, display topology, Android environment checks, voice activity, and longitudinal consistency (`active_app.rs`, `global_hotkeys.rs`, `hidden_overlay.rs`, `processes.rs`, `display_topology.rs`, `android_environment.rs`, `voice_activity.rs`, `consistency.rs`) |

`tract` is pure Rust — no WASM, no native ONNX runtime — so every model compiles for all Tauri targets including iOS and Android. The only ML remaining in TypeScript is the LBP face embedder (`src/utils/sentinel/face-embedder.ts`, pure pixel math), which consumes the boxes YuNet detects. The four per-user models (keystroke autoencoder, mouse CNN, gaze calibration MLP, and LBP face embedder) are trained on-device during calibration.

Raw behavioral data — keystrokes, mouse movements, gaze samples, video frames — **leaves the device only if the learner sends it**. Only derived integrity scores (0.0–1.0) and categorical flags are stored and transmitted otherwise, and that is enforced by the code architecture rather than by policy. The single exception exists for the learner's benefit: if a session is flagged or placed under review, they may keep that session's evidence on-device for 14 days and release it to contest the accusation. Nothing can ask them for it.

### Governance Belongs to the Qualified

Platform decisions — from curriculum standards to assessment policies — are designed to be made through **decentralised governance** where voting power derives from demonstrated expertise, not from wealth, seniority, or title. The target governance structure mirrors the knowledge taxonomy: each subject area has its own DAO, elected from its highest-impact contributors with 2/3 supermajority voting and signed, verifiable governance events.

Today, the Cardano governance validators are deployed on preprod, while local DAO submission and P2P taxonomy-ratification handlers remain retired — the skill taxonomy ships bundled with the app until live DAO governance is connected.

### No Single Point of Failure

Course content lives in iroh, a BLAKE3 content-addressed blob store on each device. Credential hashes can be anchored on Cardano (Conway era, metadata label `1697`) and verified against OpenTimestamps `.ots` proofs. Identity is derived from a 24-word BIP-39 mnemonic: four `did:peer:4` keys are derived via domain-separated HKDF-SHA256 (`#key-ed25519` signs gossip envelopes and classical VC proofs, `#key-mldsa65` signs post-quantum VC proofs, `#key-slhdsa192s` is a stateless reserve key, and `#key-xwing` seals encrypted payloads), separate from the CIP-1852 Cardano payment and stake keys; the libp2p peer identity is derived per device via HKDF over the payment key plus a device-local secret so the same mnemonic on two devices produces distinct `PeerId`s. Peer discovery happens through a private Kademlia DHT with relay-based NAT traversal.

If Alexandria the organisation disappeared tomorrow, every learner's locally-held credentials would remain verifiable, every anchored credential would remain provable on-chain, and every piece of content would remain in the iroh stores of every node that pinned it. Discovery of *new* peers still depends on the bundled Alexandria relay nodes in the network profile today — fully infrastructure-independent bootstrap (DNS seeds + user-pinned bootstrap lists) is on the post-launch roadmap.

### Offline-First by Design

Every operation works without network access. The local SQLCipher-encrypted SQLite database (210 live tables across 81 migrations), iroh content store, and encrypted vault provide complete functionality offline. Sync is opportunistic — when connectivity returns, nodes exchange updates via GossipSub topics and encrypted cross-device sync.

### Shared Devices, Separate Lives

A single laptop or phone can host any number of fully isolated learner profiles — each with its own vault, database, content cache, and network peer id. This is a first-class capability, not an afterthought: households, classrooms, and internet cafés in regions where personal hardware isn't a given can still give every learner a private, verifiable identity. Switching between profiles takes one tap and a password, biometric unlock, or family PIN/adult-assisted unlock.

### Mobile Is a First-Class Node

iOS and Android are not thin clients. The mobile app is a fully functional node — same P2P networking, content storage, and wallet as desktop. Multi-device support pairs devices sharing a BIP-39 mnemonic via an out-of-band pairing code with a fresh AES-256-GCM shared key. Biometric unlock (Face ID / Touch ID) unlocks the selected profile via platform APIs.

---

## Why This Matters

### For Policymakers

- Portable, verifiable credentials give governments a tool for workforce measurement that doesn't depend on institutional self-reporting.
- Credential inflation is structurally reduced — you can't buy a Verifiable Credential; you have to demonstrate competence with weighted, confidence-scored evidence.
- Public funding can target skills directly rather than routing through institutions as intermediaries.
- The entire system runs without servers — no data centre to regulate, no company to subpoena for learner data.

### For Educators

- Create and publish at zero cost. No platform fees, no hosting charges, no revenue splits.
- Your impact is visible and verifiable. Reputation is computed from learner outcomes, not student ratings or follower counts.
- Shape the platform you teach on. High-impact educators earn governance roles in the subject areas they contribute to.
- Classrooms and live tutoring (video, audio, screenshare) are built into the platform.

### For Employers and Recruiters

- Query for capabilities, not keywords. Search for candidates who have verified proficiency in distributed systems at the "analyze" level — not candidates who listed "distributed systems" on a resume.
- Reduce pedigree bias. Credentials carry evidence of what someone can do, regardless of where they learned it.
- Verify before you interview. Every on-chain credential is independently checkable against a public blockchain.
- Assessment integrity is built in. Sentinel scores surface whether evidence was gathered under monitored conditions.

### For Learners

- You own your credentials. They live on your device. No platform can revoke a third-party credential — status authority (revocation and suspension) belongs strictly to the issuer that signed it — and no institution can gate access to your own record.
- You control your privacy. You choose what to share and what to keep local; optional on-chain anchoring records only cryptographic hashes, never personal data.
- You learn for free. Not freemium. Not free-with-ads. Free.
- Your identity is self-sovereign. A 24-word mnemonic is your account — no email, no password recovery service, no OAuth provider. A single device can hold multiple independent identities (profiles) when hardware is shared.
- Your app works offline. Everything functions without connectivity. Sync happens when you're ready.

---

## How Alexandria Sustains Itself

Alexandria is *intended* to be structured as a non-profit: a permanent, dilution-proof veto over free learner access, held by IFFTU as a Section 8 non-profit, so that nobody — including us, including a future investor — can charge a learner for their own proof. **The instrument does not exist yet.** It has not been drafted or executed, and until it is, free access rests on the AGPL licence and on intent rather than on anything binding. Learning content, credentials, and reputation data are free today and the commitment is that they remain so permanently and unconditionally.

Revenue comes from two sources that don't compromise the mission:

1. **Recruitment services and enterprise tools** for the private sector — skill-based candidate discovery, workforce analytics, and integration APIs. These operate through the same query system available to everyone, with the constraint that learner data is never sold and all queries respect learner-controlled privacy settings.

2. **LMS services for academic institutions** — custom deployments with administrative dashboards and institutional integrations. Critically, all credentials generated within institutional deployments remain learner-owned and portable.

The platform also accepts grants, donations, and impact investment — but never investment that conditions access to content, biases governance, or introduces proprietary restrictions.

---

## The Shift

Alexandria is not another MOOC. It is an attempt to rebuild the infrastructure layer beneath education — the layer that determines how learning is recognised, how teaching quality is measured, how expertise governs decisions, and how credentials flow between people and institutions.

By putting a full node on every device — desktop and mobile — the platform's properties (credential ownership, censorship resistance, privacy) are guaranteed by architecture rather than by policy. There is no application server to shut down, no central database to seize, no API to throttle. A credential verifies with no network at all.

The honest qualification: peers still need to find each other and get through NAT, and that is what relays do. Alexandria's libp2p relays are self-hosted, open-source, bundled in the network profile, and runnable by anyone — losing them degrades discovery, not ownership (an optional on-chain registry also authorizes username-receipt issuers when configured). The iroh side is weaker today: blob transfer and tutoring media fall back to relays and DNS discovery run by a third party. Traffic is end-to-end encrypted throughout, so a relay sees who talks to whom and never what is said. Closing that gap by self-hosting iroh relays is tracked work, not a settled property. Likewise, optional server-side components — such as Alexandria Cloud for organisations running hosted assessments, the self-hosted Dolos chain HTTP endpoint, and mobile push delivery — exist for convenience without holding core learner-local records.

The bet is simple: **if you make knowledge free and make proof of knowledge verifiable, the systems built on top — hiring, governance, funding, collaboration — get fairer by default.**

---

## Get Involved

Alexandria is open-source, under active development, and looking for contributors across every discipline — engineers, educators, designers, policymakers, researchers, and learners.

- **Reference implementation**: github.com/ifftu-dev/alexandria
- **Relay server**: github.com/ifftu-dev/alexandria-relay
- **Technical specification**: [protocol-specification.md](protocol-specification.md)
