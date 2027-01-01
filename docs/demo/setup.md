# Assessment → credential → Cloud demo: setup

Status: live
Updated: 2027-01-01

The demo runs Alexandria and Alexandria Cloud side by side on one machine. It
shows:

- a learner earning and publishing a skill credential;
- an organisation requesting an assessment or an existing credential;
- an organisation asking for access to some of the learner's skills, and the
  learner granting, syncing and revoking it;
- an interview held inside Alexandria, with a panel that sends scorecards;
- an offer answered with the learner's signature;
- the validity pilot workspace.

It does not need Jev or an AI provider key.

| Document | Use it for |
|---|---|
| This page | Preparing the machine, what is seeded, limits, test data |
| [Runbook](runbook.md) | The click path, what to answer, and what to do when something does not arrive |
| [Presenter notes](presenter-notes.md) | A one-page cue card for the presenter |

## Prepare the machine

1. **Alexandria.** Open the installed app (built from this repository) and
   unlock the demo profile. Profile activation runs migrations and the bundled
   seeds automatically: the public taxonomy, synonyms, goal templates, question
   banks and items, bootstrap trust data and all nine bundled plugins. This
   happens on profile creation, mnemonic restore and unlock; locked profiles
   are seeded on their next unlock. Example courses and classrooms are added
   only on request; see [Seeded content](#seeded-content). There is no `db seed` CLI command. Unlock must succeed before
   assessment content is ready. Existing attempts and credentials are kept.
2. **Cloud.** Start Docker Desktop. From the Cloud checkout run
   `scripts/demo-assessment.sh` and wait for "listening on 127.0.0.1:8787".
   The launcher creates the empty demo organisation, activates the exported
   taxonomy, builds the console if `web/dist` is missing, and starts Ollama for
   the role-requirements step. Nothing else is seeded: no candidates,
   credentials, interviews or pilots.
3. **Organisation identity.** The launcher gives the organisation the signing
   key in `.demo/org-signing-seed` (when that file exists), claims
   `alexandria.ifftu.dev` for it as **IFFTU**, and verifies the claim against
   the DNS TXT record `_alexandria.alexandria.ifftu.dev`, which must read
   `v=alexandria-org1; name=IFFTU; key=<short-form did:peer:4 of that seed>`. If the record
   is missing or lists another key, the launcher warns and carries on, but
   Cloud refuses to send assessment requests, access requests, interview
   invitations and offers until the claim verifies. **Settings → Organisation
   identity** in Cloud shows the status and the exact record to publish. Both
   Cloud and the app read the record from public DNS, so the machine needs a
   network connection even though everything else is on loopback.
4. **Sign in to Cloud.** Open <http://127.0.0.1:8787> and choose **Continue**.
   This is a loopback-only development sign-in, not a production identity
   provider. **Settings → Organisation identity** should say **Verified**.
5. **Point the app at Cloud.** In Alexandria, **Settings → Developer →
   Alexandria Cloud address** = `http://127.0.0.1:8787` (setting
   `organisations.cloud_origin`; it saves on Enter or when you leave the
   field). **Settings → Organisations → Receive requests from organisations**
   is on by default, and the section should show *Requests* rather than "No
   Alexandria Cloud is set up". Both apps use the exported bundled taxonomy.
6. **Pick the skills.** Use **JavaScript** (`skill_javascript`) or **Big-O
   Analysis** (`skill_big_o`), which have bundled MCQ banks. Each attempt draws
   three randomised questions and needs at least 70%, so all three must be
   right.
7. **Use a fresh profile**, or a skill with no recent attempt. Normal attempt
   limits and cooldowns apply. An interrupted attempt counts; do not reload to
   change the draw.

The launcher keeps Postgres in the `alexandria-assessment-demo-db` Docker
container on loopback port 5544. The database `alexandria_demo` is separate
from `alexandria_demo_test`. Local session configuration and the taxonomy
export live under the ignored `.demo/` directory. Stopping the server or
container keeps the demo data; no other development database is reset. When
the container was made from a different Postgres image than the launcher pins
(for example after the move from 16 to 19), the launcher replaces it, says so,
and the demo starts with a fresh database.

To rehearse the whole path in one command, and the optional Cloud console
walkthrough, see [runbook §0](runbook.md#0-before-the-audience-arrives-10-minutes).

## Sentinel Dev

Press **⌘⇧S** in the unlocked app, or click **Sentinel Dev** during an
assessment. **Start camera preview** and allow the camera prompt. The feed,
face box, landmarks and gaze overlay work without diagnostics. During a
standalone skill assessment the same camera feeds face and gaze signals to
monitoring. Closing the panel or stopping the camera ends capture.

Outside an assessment the panel reports idle; typing, mouse and integrity
measurements start with an assessment. Capture and inference errors appear in
the panel. Do not open diagnostics during an assessment: that consumes the open
attempt under normal policy.

Low-data signals can show unavailable rather than a score. Three MCQ clicks do
not supply enough typing data to train or demonstrate every behavioural model.
Sentinel reports local integrity observations; it does not establish identity
or an independently proctored result.

## What the audience should understand

- The bundled factual MCQs attest **Remember**, even with a perfect score. A
  percentage score is not a Bloom rank.
- A device-issued credential is **learner-issued** and contributes **zero
  independent issuer clusters**. A valid signature is not an endorsement of
  job suitability.
- A public listing, sending a full credential to one organisation, and an
  access grant are three separate consents. Sending a credential does not
  publish a listing.
- The organisation's name in the app comes from the DNS TXT record on its own
  domain, which the app reads and checks the signature against itself. A
  request that does not verify is shown with a warning and cannot be answered.
- Cloud stores the exact signed disclosure and its verification result. The
  payload carries the signed integrity summary, not camera frames, keystrokes
  or mouse traces. The disclosure preview names the organisation and purpose.
- Verification reports **accept**, **pending** or **reject** at receipt time.
  Self-issued lifecycle state is an issuer assertion inside the holder-signed
  disclosure. Third-party status Cloud cannot read stays pending; the holder
  cannot assert another issuer's status.
- Invitations expire after 14 days. Shares are valid for at most five minutes
  and bind the holder, request, audience, nonce, skill, network and taxonomy.
  Exact retries are idempotent; a different second submission conflicts.
- Recorded results are kept for 180 days after receipt. Unanswered invitations
  have a 180-day retention deadline from creation and are marked expired by the
  retention worker. Deleting a retained run also deletes its disclosure.

## Recovery and limits

- If final telemetry persistence fails, the attempt stays ungraded and the
  same frozen answers can be retried.
- If monitoring finalised but grading failed, reopening the same assessment or
  request recovers the frozen submission. Changed item contents cannot silently
  alter grading.
- If monitoring was interrupted before a terminal summary existed, start a new
  attempt under the normal policy.
- If sharing fails, keep the preview open and retry the same payload within
  its five-minute lifetime. After expiry, create a new preview if the request
  is still pending. Refresh Cloud before creating another request after a lost
  response.
- A durable offline send queue and continuously refreshed issuer-status
  fetching are follow-up work, not part of this demo.

The demo source setup does not replace profile storage. The installer keeps a
copy of the previous application bundle; the installation receipt says where.

## Seeded content

New profiles start empty. Example content is added only when someone asks for
it, and stays on that device:

| | Test-data picker | Instructor example loaders |
|---|---|---|
| Where | **Settings → Developer → Test data**, in published alphas on a test network, debug builds and `dev-seeding` builds | **Teach → My Courses**, in every build |
| Courses | Ten example courses, two video courses, seven tutorials | The ten example courses |
| Discussions | Ten example threads with comments and votes, six prompt drafts | None |
| Classes | Three classrooms you own, three example classes you have joined | None |
| Governance | Nine proposal drafts. Test councils are [set up from Community](#test-councils) | None |

Neither path publishes anything to the network. The former automatic rollout on
profile activation is off (`AUTO_SEED_DEMO_CONTENT` in
`src-tauri/src/commands/demo_courses.rs`). Examples that an earlier version
installed stay in their profile, with any edits.

### Sharing a seeded course with another device

Seeded courses are ordinary drafts. To test distribution between devices, open
one under **Teach → My Courses** and publish it with the normal signed
publication flow. Connected devices then find it in their catalogue. Seeding a
course, or opening it, never publishes it. Example threads and joined classes
cannot be published.

### Instructor drafts and the plugin showcase

Add **Teach** in **Settings → Workspaces**, then open **Teach → My Courses**. The example drafts (lessons,
quizzes and video clips) and Plugins Showcase are there once loaded.
**Load example courses** and **Load plugin showcase**, in the dashed row at the
foot of the list, add them; repeating an import keeps edits. Publishing uses the normal signed publication flow. Retired placeholder
media, fabricated personas and learner results are not imported.

Plugins Showcase has twelve plugin lessons and three video lessons; each plugin installs when a learner
enrols or opens its lesson. Open **Plugins Showcase → Review → Preview**, then
**Prepare and enroll** and **Continue learning**. Microphone access is
requested only when a music lesson needs it. No scores, credentials or reviews
are seeded.

**Prepare and enroll** on an owned draft uses the same signed course document
and blob preparation as publication, keeps the course in draft, and skips the
catalogue entry and P2P announcement. Enrolment stays bound to the verified
document CID and version; unsigned seed data is not accepted. The player sends
unenrolled learners through the same plugin pre-flight, and errors appear
inline.

### Discussions

The **Discussions** feed holds credential-qualified peer publications:
text/link/video threads, nested comments (eight levels), one up/down vote per
DID, new/top/most-discussed sorting, author edits, tombstone deletion and
signed reports. Reports do not remove posts automatically. Posting and
commenting use the topic qualification checker. The seven read-only example
viewpoints are gone; activation deletes only those known bundled rows. The
test-data picker can add local example threads (see
[Development test-data picker](#development-test-data-picker)). Old
`/opinions` links still work; navigation uses `/discussions`.

The pinned demo policy trusts the `demo` profile's public DID
`did:peer:4zQmTPcR94Bv5cYpydMAztkTrfGiy4twmV5zLamXx9Ba2Kyu` for `sf_cs` and
`sf_web` at Apply (2) or above, through the accepted-issuer or accepted
course-endorsement routes. Owning that profile grants nothing by itself and
creates no qualifying credentials.

Before publishing, the UI discloses that the post and the qualifying
credential or endorsement evidence are shared with peers. Uploaded media is
public content-addressed data (25 MiB limit), not a private attachment.
Connected nodes relay and validate signed events on the Opinions gossip topic.
Offline delivery needs a connected peer that kept the history; there is no
central archive.

The rehearsal learner profile (`demo_learner`, endorsed by `demo`) has eight
published demo threads and six comments, including a nested reply and author
starter replies, all by that one learner through the normal composer. They are
labelled demo prompts and do not represent independent participants. Other
profiles receive them through the normal peer exchange; seeding never
publishes under a new user's identity. Live receipt on a second device has not
been verified.

### Completion endorsements

The completion endorsement request includes the exact public signed course
document, so it can be reviewed on another profile or an offline device.
Signing verifies its BLAKE3 CID and author signature, matches course ID and
version, then enforces the document's attestor policy. Bare binding requests
still work when the instructor already has the exact document. In rehearsal,
`demo_learner` completed the Full-Stack course checkpoint (3/3), the `demo`
profile signed the completion request, and the endorsement was verified and
imported back into the learner profile with the policy satisfied.

### Classrooms, live rooms and video labs

Three owned classrooms (Algorithms Study Group, Web Development Cohort, Design
Critique Circle) provide seven starter channels. The current user owns them;
the picker adds demo members to two of them.
Classrooms and live tutoring fill the content area; on phone and tablet,
channels and members open as drawers.

Tutoring attendance uses signed room heartbeats, independent of camera and mic.
A local observer does not count as an attendee. Empty rooms expire after 300
seconds (checked every ten seconds while unlocked). A known ended invite is
rejected; an unfamiliar invite needs a reachable participant before media
opens. A partition cannot prove global absence, so unreachable sessions show
an explanation rather than claiming the host ended.

**Algorithm Essentials — Video Lab** and **Web Foundations — Video Lab** each
have four narrated videos and four transcript lessons; use **Prepare and
enroll**. Two kinds of video ship with the binary:

- 36 narrated MP4s: eight of these lessons, 21 English course lessons and seven
  retained discussion clips. They are labelled AI-generated with synthetic
  narration. Sources and transcripts are in
  `demo-world/content/resources.json` and `english-videos.json`; regenerate the
  former on macOS with Python + Pillow, FFmpeg and
  `scripts/generate-demo-videos.py`.
- 20 silent clips of open-licence footage, used by the other nine example
  courses and five tutorials. Each is followed by a notes lesson with prompts, a
  transcript and the credit. Sources and licences are in
  `demo-world/content/open-videos.json`.

The clips come from Wikimedia Commons and are CC0, public domain or CC BY. They
were re-encoded, most were cut or resized, and all sound was removed, so none
carries music; `open-videos.json` lists the changes to each. The credit is also part of
each notes lesson, so it stays with a published course.

| Source | Author | Licence | Clips |
|---|---|---|---|
| [15 Sorting Algorithms in 6 Minutes](https://commons.wikimedia.org/wiki/File:15_Sorting_Algorithms_in_6_Minutes.webm) | Timo Bingmann | [CC BY 3.0](https://creativecommons.org/licenses/by/3.0) | `ov_selection_sort`, `ov_quick_sort` |
| [Dijkstra Animation](https://commons.wikimedia.org/wiki/File:Dijkstra_Animation.gif) | Ibmua | Public domain | `ov_shortest_path` |
| [What is "The Web" and how does it work- - Web Demystified, Episode 0](https://commons.wikimedia.org/wiki/File:What_is_%22The_Web%22_and_how_does_it_work-_-_Web_Demystified,_Episode_0.webm) | Mozilla Hacks | [CC BY 3.0](https://creativecommons.org/licenses/by/3.0) | `ov_web_request` |
| [Perceptron Animation, Linearly Separate Gaussian Cloud, Cooled Learning Rate](https://commons.wikimedia.org/wiki/File:Perceptron_Animation,_Linearly_Separate_Gaussian_Cloud,_Cooled_Learning_Rate.ogv) | Viet The Nguyen | [CC0](https://creativecommons.org/publicdomain/zero/1.0/) | `ov_perceptron` |
| [How Quantum Key Distribution Works (BB84 & E91)](https://commons.wikimedia.org/wiki/File:How_Quantum_Key_Distribution_Works_%28BB84_%26_E91%29.webm) | Improbable Matter | [CC BY 3.0](https://creativecommons.org/licenses/by/3.0) | `ov_public_key`, `ov_xor_key` |
| [Hunt and peck typing — Monkeytype benchmark](https://commons.wikimedia.org/wiki/File:Hunt_and_peck_typing_%E2%80%94_Monkeytype_benchmark.webm) | C40115 | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0) | `ov_typing_search` |
| [Speed typing with dvorak](https://commons.wikimedia.org/wiki/File:Speed_typing_with_dvorak.webm) | Enteryourname0000 | [CC0](https://creativecommons.org/publicdomain/zero/1.0/) | `ov_typing_fluent` |
| [Dice-rolling-slowmotion-2018-9](https://commons.wikimedia.org/wiki/File:Dice-rolling-slowmotion-2018-9.webm) | Nesnad | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0) | `ov_dice` |
| [KU machine binary tree](https://commons.wikimedia.org/wiki/File:KU_machine_binary_tree.webm) | Cosmia Nebula | [CC0](https://creativecommons.org/publicdomain/zero/1.0/) | `ov_binary_tree` |
| [Video of a conservator paging through the Constitution of Pylyp Orlyk](https://commons.wikimedia.org/wiki/File:Video_of_a_conservator_paging_through_the_Constitution_of_Pylyp_Orlyk.webm) | National Archives of Sweden (Riksarkivet) | [CC0](https://creativecommons.org/publicdomain/zero/1.0/) | `ov_orlyk_constitution` |
| [US Constitution -- The "Fifth Page" (Transmittal Page)](https://commons.wikimedia.org/wiki/File:US_Constitution_--_The_%22Fifth_Page%22_%28Transmittal_Page%29.webm) | US National Archives | Public domain | `ov_constitution_care` |
| [West Point Quarters B-Roll](https://commons.wikimedia.org/wiki/File:West_Point_Quarters_B-Roll.webm) | United States Mint | Public domain | `ov_mint_quarters` |
| [Rowing - sport - odaiba - japan - 2016 6 19](https://commons.wikimedia.org/wiki/File:Rowing_-_sport_-_odaiba_-_japan_-_2016_6_19.webm) | Nesnad | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0) | `ov_rowing_crews` |
| [Rowing competition on the Manning River](https://commons.wikimedia.org/wiki/File:Rowing_competition_on_the_Manning_River.webm) | JaredMcKenzie | [CC0](https://creativecommons.org/publicdomain/zero/1.0/) | `ov_river_portrait` |
| [Temporal Control and Hand Movement Efficiency in Skilled Music Performance, Video S1](https://commons.wikimedia.org/wiki/File:Temporal-Control-and-Hand-Movement-Efficiency-in-Skilled-Music-Performance-pone.0050901.s001.ogv) | Werner Goebl and Caroline Palmer | [CC BY 2.5](https://creativecommons.org/licenses/by/2.5) | `ov_piano_hand_mp4`, `ov_piano_hand_webm` |
| [Elementary Statistics Video Lecture Linear Regression and Correlation](https://commons.wikimedia.org/wiki/File:Elementary_Statistics_Video_Lecture_Linear_Regression_and_Correlation.ogv) | Susan Dean, Barbara Illowsky | [CC BY 3.0](https://creativecommons.org/licenses/by/3.0) | `ov_scatter_plot`, `ov_regression_errors` |

All clips are H.264 MP4 except `ov_piano_hand_webm`, which is VP9 WebM; the
lesson before it plays the same clip as MP4 for devices that cannot decode
WebM. To change a clip, edit its entry and run
`node scripts/generate-open-videos.mjs [video-id ...]` (needs FFmpeg with
libx264 and libvpx-vp9). The build indexes
every clip in `demo-world/content/videos`, so a new one needs no other entry.

A release build does not carry the videos. Each one downloads when its lesson
first opens, which needs a connection, then plays offline. Open every video
lesson once before a demo without a network. Development builds copy a seeded
course's videos from `demo-world/content/videos` instead. Publishing a course
fetches any it still lacks, and peers fetch the videos of a published copy by
content hash.
Course thumbnails are backfilled on unlock only when both thumbnail fields are
empty.

Fabricated credentials, reputation, chain observations, devices, sync history,
tutoring history and retired governance records are excluded.

### Governance

Governance supports signed founding-genesis review and pinning. The
[temporary single-operator preprod genesis](../default-network-genesis.md) is
bundled and verified against its DAO ID, exact BLAKE3 envelope digest, network
scope and all 21 founder signatures. Creating or restoring a profile pins it
automatically; unlocking an existing profile does not change its anchors.
**Community** shows the status and offers explicit acceptance for existing
profiles. Live proposals and voting would also need committee services,
qualified-voter admission, signed vote receipts and outcomes, verified
ingestion, and UI. The former local DAO/proposal implementation must not be
used as a substitute.

### Test councils

On test networks, wherever the [test-data picker](#development-test-data-picker)
is available, **Community → Set up test councils** creates working councils.
They are separate from the genesis above and grant no authority.

Setting up creates seven ordinary profiles on this device, all with the password
you choose, and three councils: Computer Science, Mathematics and Languages.
The same five people sit on all three.

| Profile | Part |
|---|---|
| Amara Okafor | Seat 1; signs each result |
| Mateo Álvarez, Mei Lin, Priya Raghavan, Ravi Kumar | Seats 2 to 5 |
| Leo Fischer, Sana Malik | Course authors, off the council, with one course draft each |

To carry a proposal through:

1. Unlock a member's profile and propose a skill, a subject or a new pass mark.
2. Wait for the discussion to end (5 minutes with short waiting times, otherwise
   2 days), or choose **Open voting now** on a council with short waiting times.
3. Vote from three members' profiles. Three "for" votes pass a proposal.
   Voting stops as soon as no vote still to come could change the result. A
   member who has not voted by the deadline counts as abstaining.
4. Unlock Amara's profile. Opening **Community** signs the result.

A decision changes only profiles that follow the council. Members follow their
own councils from the start; anyone else chooses **Follow council**, and can stop
at any time, which removes the added skills and restores the original pass marks.
A new pass mark applies to a learner's own new attempts, and earned credentials
keep their result.

To take a copying report through, on councils with short waiting times:

1. As Leo, publish "Sorting for Beginners". As Sana, publish "Algorithms, Step
   by Step". Both are under **Teach → My Courses**, and both lessons in
   each share a sentence with the other course.
2. As Sana, open Leo's course, choose **Report copying**, add the matching
   passages and send the report. Only the two authors can see it.
3. As Leo, open the report from the notification or **Community**, and reply.
4. As Sana, choose **Ask the council to decide**.
5. Open **Community** as each council member. The three who were drawn see "Your
   review is needed". Sign as all three, then open each of those profiles once
   more so their reviews open. Two that agree make the ruling.
6. Look for the course from a profile that follows the council. After "Copied
   without credit" it is gone from search, and its page says why and links to
   the ruling.
7. As Leo, either appeal, which goes to the two members who did not review the
   report, or credit the source, publish again and choose **Send the new version
   for checking**. Once a reviewer signs "It is fixed", the course returns.

| Step | Short waiting times | Otherwise |
|---|---|---|
| Time to reply | 1 hour | 14 days |
| Time to review | 1 day | 3 days |
| Time to appeal | 1 day | 14 days |

With short waiting times, **Move on now** ends a wait early. A reviewer who
misses the deadline, or steps aside, is replaced by another member with no link
to either course. If nobody is left, there is no ruling.

Every proposal, comment, vote and result is a signed record. Profiles on one
device share them through a folder; devices swap them when they connect. Each
profile checks every record itself. **Community → Members → Remove from this
profile** takes a council off that profile for good and out of the shared
folder; other profiles keep theirs. The profiles are deleted from the profile picker, like any other.
On a mainnet profile councils do not exist.

## Development test-data picker

**Settings → Developer → Test data** is available on desktop and phones in:

- published alphas (version `x.y.z-alpha`) on a test network;
- debug builds, and optimised builds with the Cargo feature `dev-seeding`.

Stable releases, other prereleases and mainnet builds do not have it, and their
backend refuses its commands. In a published alpha the Developer section holds
only test data: the other developer tools stay in development builds, and the
Alexandria Cloud address stays under **Settings → Advanced**.

Open **Settings**, switch the list from **Essentials** to **Advanced** or
**All**, and choose **Developer**; searching for "test data" also finds it. The
picker lists the bundled courses, plugins, question banks, goal templates,
videos, thumbnails, tutorials and example calls, and these three groups:

- **Discussions:** ten example threads by demo people, with comments and
  votes. They are local and read-only: replies, votes and edits are refused.
  Six **discussion prompts** open as drafts in the normal composer, with its
  credential gate and publication consent.
- **Classes:** the three classrooms you own, two of them with demo members when
  the picker installs them, and three classes run by demo people that you have
  joined, with channel history. None of them use classroom sync.
- **Proposal drafts:** nine discussion drafts, one per subject field, with that
  field preselected. They are not council proposals and cannot be voted on.

Demo people are display-only: they have no keys or profiles and never reach
the network. After seeding, entries in these groups link to their draft, **Discussions**
or **Classes**.

Development profiles get the required taxonomy, synonyms and global plugins on
startup; optional content is opt-in rather than added on each unlock.
Onboarding and the Goals picker read the bundled role/exam/curriculum catalogue
offline even with no goal-template rows.

- **Seed:** choose resources (or **Seed everything**) → **Review selection**,
  which lists dependencies in installation order → **Seed these resources**.
  One run reports added, kept and failed resources. Retry is idempotent and
  keeps edited rows. The review shows the current resource and whether it is
  compiling a grader or installing data. Grader compilation runs on a blocking
  worker outside the database executor, so other queries continue.
- **Reset:** **Reset selected** and **Reset all seeds** preview the local
  records to remove (edits, enrolments, progress, notes, attempts, classroom
  messages) and need a confirmation checkbox. The backend binds the
  confirmation to a digest of the affected records and rejects a stale review.
  Reset runs in one transaction; required global plugins, active assessments
  and calls, and shared dependencies are kept with an explanation. Issued
  credentials, completion evidence, integrity history, learner goals and
  public P2P copies remain. Media pins and plugin registrations are removed;
  cached immutable files stay for reuse. Only the selected seeds are removed;
  the seeds they depend on are not selected for you.
- Commands need an unlocked profile and its active session lease. No attempts,
  credentials, enrolments or signed public discussions are synthesised. The only
  example votes are the local ones on example threads.

What a reset does to the three groups:

| Seed | Removed | Kept |
|---|---|---|
| Example thread | The post, its comments and its example votes | The whole thread, if it has a real reply, vote or report |
| Class, owned or joined | The class, its channels, messages, memberships and group key | The whole class, if it has activity from outside the example: your own message, a real member, a join request, a call or sync state. End an active call first |
| Prompt or proposal draft | The draft, including your edits | Anything already published from it |

Test councils are not seeds, so a reset leaves them alone. A
published alpha also keeps a question bank you have attempted, because past
attempts set the wait before the next one. Development builds remove the
attempts too.

In every build, a plugin that holds work from a course outside the reset is
kept. Reset the test data before moving a profile to a stable release, which
has no picker to remove it with.

**Android performance retest:** use a profile with missing code-editor plugins,
and record the commit, added/kept/failed counts and the per-resource `seed ...
completed in ...` log timings. An all-kept retry only shows idempotence. Do not
reset learner data just to get a fresh sample. The 2026-10-22 Android 16 run
(ARM64 debug APK) logged 53 added, 26 kept, none failed, 56.5 s of summed
per-resource work; each JavaScript/TypeScript/C++ editor took about 8.5 s and
Python 18.3 s (previously 74–156 s per editor plugin). These are summed
resource timings, not end-to-end UI timings.

**CI artifacts with test data:** dispatch **Validate (Desktop)** and
**Validate (Mobile)** with a non-`v` tag, `dev_seeding=true` and every platform
enabled (iOS with `ios_export_method=debugging`). See
[Releasing](../releasing.md#cutting-a-release). Test installers use the normal
application identity, so they can replace an installed app; profile data is
kept. Desktop validation keeps the updater configuration needed for startup
but disables its endpoints and artifacts. A successful build is not evidence
of camera or P2P behaviour on a device; record those checks separately.
