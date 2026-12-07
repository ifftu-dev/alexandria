# Interview Assistant

Status: live
Updated: 2026-12-06

> Local-first support for planning, conducting, transcribing, and reviewing
> structured interviews — for instructors, and for panelists on an
> organisation's interview held in Alexandria. The attributed transcript is the
> durable record; raw audio and video are not recorded in the current release.

## Scope and status

The interview assistant is available in Instructor mode at `/interviews`. It
reuses Alexandria's live tutoring transport and visual language while keeping
the interview record in a separate, private data model. The same session and
review pages also serve as a panel seat on an interview an organisation
schedules in Alexandria Cloud (see [Panel seats](#panel-seats-on-an-organisations-interview));
those live under `/panel` and do not need Instructor mode.

The shipped workflow includes:

- standalone interview plans or plans linked to a sponsored role assessment;
- an objective, duration, ordered criteria, and interviewer/candidate/observer
  participants;
- per-participant choices for transcription and any requested integrity,
  camera and voice checks;
- live audio/video, screen sharing, chat, device controls, and
  connection diagnostics from live tutoring;
- speaker-attributed local or remote captions, with manual attributed entry as
  the universal fallback;
- deterministic follow-up suggestions based on the latest answer and uncovered
  criteria;
- coverage tracking, private interviewer notes, and an editable summary and
  conclusion; and
- a JSON export that uses participant pseudonyms and excludes private notes by
  default; and
- for a panel seat, a scorecard sent to the organisation from the review.

This is deliberately not a raw-media recorder. The `record_audio` and
`record_video` schema fields reserve the consent/data-model boundary for future
work, but the current UI keeps both off and stores no audio or video recording.
The follow-up recommender and summary generator are deterministic local helpers,
not remote or generative-AI services.

## User flow

1. **Prepare** — create a plan, optionally select a role assessment, name the
   participants, and define the objective and criteria.
2. **Record choices** — answer for your own seat in the lobby. In a standalone
   interview, use **Hand over** so someone without a device can answer in
   person. Each capability stays off for that person until they allow it.
3. **Conduct** — create the encrypted live room, capture attributed text, mark
   criteria, save private notes, and accept or dismiss follow-up suggestions.
4. **Review** — edit the generated evidence-oriented draft, record a conclusion,
   inspect the transcript and criteria coverage, and export if needed.
5. **Delete** — delete immediately or allow the configured retention period to
   expire.

The routes are:

| Route | Purpose |
|---|---|
| `/interviews` | Plan and list interviews |
| `/interviews/:id` | Consent/preflight and live interview workspace |
| `/interviews/:id/review` | Opens on Summary, with coverage, conclusion, transcript and export |
| `/panel/:id` | A panel seat: the organisation's brief, consent/preflight and the live workspace |
| `/panel/:id/review` | Opens on Scorecard, with supporting evidence and the last accepted submission |
| `/my-interviews` | The candidate's invitations, upcoming interviews and offers |
| `/interview-room/:id` | Candidate lobby for an interview held in Alexandria |
| `/interview-call/:id` | Candidate call and closing card |

## Panel seats on an organisation's interview

An organisation can hold an interview inside Alexandria instead of on a meeting
link. It schedules the interview in Alexandria Cloud with **Where: In
Alexandria**, the criteria the panel assesses, and one to six panelists. Cloud
returns each panelist a join link once:

```text
alexandria://interview/join?cloud=<Cloud origin>&id=<interview>&panelist=<seat>&token=<token>
```

The token is the seat's only credential, so the link is accepted only on the
custom scheme (never an `https` URL that browsers and servers log), and its
Cloud origin must be `https`, or `http` on loopback for local testing.

**Asking first.** Opening a link contacts the Cloud it names, so a link that
arrives from outside the app asks before anything is fetched. The app reads
the link with `interview_panel_check_link`, which contacts no server: it
returns the host the link would contact and whether this device already holds
that seat on that Cloud. Unless it does, the app's confirmation dialog names
the host and says the app will contact it, with *Open interview* and *Cancel*;
Cancel fetches nothing and creates no session. A link pasted under Settings →
Organisations opens without the question. See [Deep linking](deeplink/README.md).

**Opening the link.** The desktop app (as a deep link, or pasted under
Settings → Organisations → *On an interview panel?*) hands the link to
`interview_panel_open` (`commands/interview_panel.rs`). It fetches the
interview from Cloud with `Authorization: Panelist <token>` and creates an
ordinary local interview session: the organisation's criteria, the panelist as
interviewer, the other panelists as interviewers, and the candidate. Opening
the same link again reuses that session. The page shows the organisation, role
and candidate, the chosen time, the panel, whether the room is open, and any
skills the candidate has shared with that organisation.

**Starting.** Once the candidate has accepted the invitation and the panelist
has answered for their own seat, **Start interview** opens or joins the room.
Other participants can give their choices as they arrive. The lobby and the
**People** panel show which choices each person allowed, declined or has yet
to answer.

**Whose choices count.** For each room opening, Cloud authenticates each
panelist's seat and the candidate's identity key authenticates their device.
The panel accepts a signed choice only for the matching seat and opening.
While the panelist is connected, the room saves changes even when the call is
minimised. Rejoining the same opening keeps the latest choice, so an older
message cannot undo a withdrawal. A new opening requires fresh choices from
remote participants.

**The candidate.** Under **Interviews**, accept the invitation and choose
**Join interview** from 15 minutes before the chosen time. The lobby checks
with Cloud using the learner's key and waits for a panelist to open the room.
The candidate can allow the panel to keep a transcript of what they say and,
if the organisation requested it, choose whether to run the integrity check.
Automatic join waits for their answer to the requested check. If they leave
the lobby while joining, the app leaves any room it just joined and abandons
any check it started.

During the call, open **More → Your choices** to change what the panel may
capture. Captions are a separate control and stay in memory on the candidate's
device. When the candidate leaves, including from the minimised call, or
the panel ends the room, **The interview has ended** shows the integrity
summary sent to the organisation, offers a retry for an unsent summary, or
confirms that nothing was shared from this device.

**Scorecard.** A panelist's review opens on **Scorecard**. On desktop,
Transcript, Summary, Integrity and Notes sit in a tabbed pane beside it. On a
phone, use the review tabs to consult that evidence. A standalone interview
opens on **Summary**. Only panel seats have a scorecard.

Each criterion shows its coverage and an optional rating from **1 Weak** to
**4 Strong**. Clear a rating to return to **Not rated**. Choose a
recommendation (strong yes, yes, no or strong no) and optionally add up to
4,000 characters of scorecard notes. The send button stays at the bottom of
the pane and names the organisation. Cloud shows the panelists' scorecards
side by side.

Once Cloud accepts the scorecard, the app saves the submitted ratings,
coverage, recommendation, scorecard notes and send time with the local
session. Reopening the review, even offline, shows that submission and its
**Sent at** time. Choose **Edit and send again** to revise it. Sending requires
a connection to Cloud. An accepted resend replaces the scorecard for that seat
and updates the local receipt. A rejected first send leaves the seat unsent.
If Cloud rejects a resend, the previous accepted scorecard and its time remain
available on reopening.

**Sentinel.** A panel seat never starts Sentinel. Integrity monitoring belongs
on the candidate's device, and the seat's session is created with Sentinel
off. The organisation can ask for it there: an invitation with
`integrity_check` makes the waiting room ask the candidate, before **Join**,
whether to run the check and whether to allow camera and voice checks. If they run it,
the summary their app sends when they leave the call (outcome, score, flag
counts, camera coverage, assurance level and verification rung) appears on the
panel seat, on the scorecard page and in Cloud, marked as the candidate's app's
own report. See [Sentinel](sentinel.md#candidate-integrity-check).

**Live signals.** The **Signals** tab is exclusive to panel seats. It requires
an explicit, unrevoked choice allowing voice checks on the candidate's
participant record for this opening. Withdrawing voice checks hides the tab.
When the tab is available, a panelist can press **Mark question asked**.
The candidate's app times the candidate's next answer in their own
voice and sends back the delay, the candidate's usual delay, and whether a
look down or another voice came just before. Voice checks are signal
processing on the call's own microphone stream: no transcription, no model and
nothing stored. Each signal is signed by the sending node, and the candidate's
app accepts question markers only from the panel. Signals are a reason to ask,
not a verdict.

**Live segments.** After an unscripted stretch of questions, a panelist can
press **Live segment done** in the same Signals tab. The candidate's integrity
check records the live verification, and the report then carries the `live` rung.

**Roles that require `live`.** An organisation's role can require the `live`
rung. For a hosted attempt, the organisation's Cloud holds the credential
(`held`; the candidate's app offers to check again) until an interview for
that candidate and role, recorded as conducted and not rejected after the
attempt closed, holds an integrity report whose rung is `live`, then issues
it. Nothing is added to the
interview itself. Limitation: a role issued from a sponsor's own device
(answers on the candidate's device) cannot reach `live` this way yet. The
segment is recorded only in the interview's own integrity check, not in the
role attempt's session, so issuance there stays refused with
`rung_below_minimum`.

## Architecture

```text
participant microphone
        │
        ▼
on-device speech recognition ── final text only ──► encrypted tutoring room
        │                                                │
        │ local final segment                            │ remote final segment
        └──────────────────────────┬─────────────────────┘
                                   ▼
                     consent + participant match
                                   │
                                   ▼
                    per-profile SQLCipher database
                  transcript / criteria / notes / review
```

Live media and room messages remain owned by `tutoring`. The interview command
module owns only the durable record. This separation lets tutoring captions be
useful without silently turning every tutoring room into a recorded interview.

### Speech-to-text and speaker attribution

`useLocalSpeechRecognition` exposes speech recognition only when the WebView
supports the explicit `processLocally` control. If that guarantee is absent,
speech recognition is treated as unavailable; Alexandria does not fall back to
a hosted transcription service. Manual attributed transcript entry remains
available.

A participant who enables captions sends final text, confidence when available,
their iroh node id, and room display name over the existing encrypted room
gossip channel. The internal payload is prefixed with `ALXTR1` so it cannot be
decoded as an older chat message. Tutoring keeps these messages in memory only.

The interview host persists a remote segment only after matching it to an
interview participant who consented to transcription. Matching prefers the
participant's stored `peer_id`, then an exact normalized display name, then the
sole eligible participant. Ambiguous messages remain unassigned instead of
being guessed. The persisted `speaker_label` is taken from the participant row,
not trusted from the incoming message.

### Follow-up recommendations and summaries

The current recommender is deterministic and runs against the local transcript.
It can ask for:

- a baseline or measurement when an outcome is asserted without a number;
- the candidate's individual contribution when an answer uses collective
  language;
- failure modes and mitigations when an answer discusses a system component;
- a concrete, step-by-step example after a short answer; or
- evidence for the next criterion still marked `not_covered`.

Each criterion can carry follow-ups written in the preparation view. An
uncovered criterion suggests its next authored follow-up ahead of the generic
one. When a live signal comes with a concern (an answer much later than the
candidate's usual, or a look down or another voice just before), the panel gets
a suggestion for the criterion that question was about.

At most three suggestions are added for a trigger, and each can be marked
`asked` or `dismissed`. The summary generator produces an editable draft from
criterion coverage and the five latest timestamped transcript highlights. It
does not infer a hiring decision.

### Sentinel

Interview sessions can use the complete Sentinel signal pipeline already
available to assessments. Monitoring runs on the conductor device and therefore
describes activity visible to that device; it is not remote surveillance of a
candidate on another device. The interviewer attached to the conductor device
is monitored first, with a candidate-only session as the fallback.

Sentinel starts only when that participant has accepted Sentinel processing.
Camera-derived checks additionally require their camera choice. An integrity
session is stored with `purpose = 'interview'`. During the live interview, a
warning or critical finding moves the integrity session to `review`, and
findings on two independent channels mark it `flagged`; neither suspends or
ends the interview assistant workflow. Interview-purpose sessions
also do not stage camera frames for the assessment appeal-evidence flow.

## PII and privacy boundaries

| Boundary | Current behavior |
|---|---|
| Storage | Interview rows live only in the active profile's SQLCipher database. |
| Sync and global gossip | Interview tables are excluded from cross-device sync and libp2p gossip. |
| Room transport | Final caption text and a room display name travel only to current peers over the encrypted tutoring room. Relays can still observe connection metadata. |
| Consent | Choices are recorded per participant and capability. A participant with transcription disabled or revoked cannot have a segment appended. |
| Audio/video | Used for the live call, but no raw interview recording is retained. |
| Speech recognition | Enabled only with an explicit on-device-processing capability; there is no cloud fallback. |
| Attribution | Durable segments require a known, consenting participant. Ambiguous remote speakers are not persisted. |
| Notes | Interviewer notes are local and private; they are excluded from export unless the instructor deliberately includes them. |
| Candidate integrity check | Runs only if the organisation asked and the candidate agreed. Only the summary leaves the candidate's device; the candidate keeps a copy of what they sent. |
| Panel seats | The transcript, private notes, summary and conclusion stay on the panelist's device. Only the scorecard the panelist sends — ratings, coverage per criterion, a recommendation and its notes — goes to the organisation's Cloud. The seat's token is stored with the local session so the review can still reach Cloud. |
| Export | Pseudonyms are on by default. Including names or private notes is an explicit local export choice. |
| Retention | Configurable from 1–365 days, default 30. Expired interviews are hidden and purged when the interview list opens; they can also be purged or deleted explicitly. |

Export downloads a JSON file outside Alexandria's encrypted per-profile storage
boundary. The instructor is responsible for the download destination and
subsequent handling of that file.

## Data model and IPC

The baseline schema holds six interview tables and the `purpose` column on
`integrity_sessions`:

- `interview_sessions`
- `interview_participants`
- `interview_criteria`
- `interview_transcript_segments`
- `interview_notes`
- `interview_followups`

Migration 16 (`interview_panel_link`) adds `cloud_url`, `cloud_interview_id`,
`cloud_panelist_id`, `cloud_panel_token` and `cloud_org` to
`interview_sessions`, with one session per Cloud interview and seat.
Migration 17 (`interview_integrity_reports`) keeps the candidate's copy of each
integrity result they sent. Migration 37 (`interview_criterion_followups`) adds
`follow_ups_json` to `interview_criteria`. Migration 57
(`interview_panel_sent_scorecard`) stores the accepted scorecard and send time
in `interview_sessions.sent_scorecard_json` and `interview_sessions.sent_scorecard_at`.
Migration 60 records voice checks, where the participant answered and which
seat belongs to this device. Migration 67 stores the room opening and the
time of each remote seat's latest authenticated choice. On upgrade it clears
remote choices recorded without seat authentication in unfinished panel interviews.

The `commands/interview.rs` module exposes create/list/get, consent, transcript,
follow-up, criterion, note, lifecycle, summary/review, deletion, and expiry-purge
operations. `commands/interview_panel.rs` adds `interview_panel_check_link`
(read-only: parses a join link and looks up the local seat, contacting no
server), `interview_panel_open`, `interview_panel_status`, `interview_panel_set_room` and
`interview_panel_scorecard`; the candidate's `hiring_interview_room`,
`hiring_interview_integrity_send` and `hiring_interview_integrity_sent` are in
`commands/hiring.rs`. See [Database Schema](database-schema.md) for the table summary and
[Sentinel](sentinel.md) for integrity semantics.

## Shared live-session UI

The standalone interviewer and the organisation's panelist share a call
layout. The status strip shows the title, elapsed time and any planned
duration. It also shows active capture indicators and, on larger screens,
connection quality. Open **More** for devices, connection details and Sentinel
state. In a two-person call the other person fills the stage, with your
self-view in an inset. Larger desktop calls use a grid. The desktop control
bar provides microphone, camera, screen sharing, captions, Chat and Guide.
Its **End interview** button stays in view and asks for confirmation.

Both seats have **Guide**, **Transcript**, **Notes**, **Chat** and **People**.
Use Guide to mark criterion coverage and track follow-up questions. Panelists
rate criteria later in review. Notes are private to the seat, while Chat
reaches everyone in the call. Signals follows the candidate consent rule
described above. The Invite panel belongs to open tutoring calls.

At window widths of 1,280 pixels and up, the tabs sit beside the stage in a
resizable panel. From 1,024 to 1,279 pixels the panel starts closed. Guide
opens in a drawer and Chat opens beside the stage. On smaller screens, opening
a panel places it below the controls. The transcript scrolls within its panel.
The desktop sidebar collapses during the call and returns to its previous
state afterwards.

The interview and tutoring screens share participant tiles, media controls
and connection diagnostics. Tutoring captions use the same on-device speech
recognition and encrypted transport and stay in memory.
