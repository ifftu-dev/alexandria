# Child safety across rooms/tutoring, verified independent help requests, and discreet lock-screen notifications

Status: implemented
Updated: 2026-12-06
Triage: done
Repos: alexandria
Part of: ../guardian-family-learning-spec.md
Blocked by: 01-per-recipient-guardian-protocol.md

## Work

Enforce protective defaults in tutoring and live rooms, provide an honest help-request route with verified independent contacts that guardians cannot remove, distinguish real delivery receipts, and keep lock-screen notifications discreet.

- **Tutoring & rooms safety** (`src-tauri/src/tutoring/manager.rs`, `src-tauri/src/commands/tutoring.rs`, tutoring UI):
  - Start camera and microphone **OFF** (`video_enabled: false`, `audio_enabled: false`) on both create and join, and verify both stop immediately on leave/exit.
  - Keep unknown-adult invitations closed for minors; require guardian approval for a new tutor or room (`tutor_room_approvals`).
  - Let the child decline or leave immediately and block future invitations from that host (`blocked_hosts`).
- **Safety contacts & verified independent help route**:
  - Separate ordinary family contacts (managed by linked adults) from `verified_independent` contacts (managed solely by their responsible organisation; linked adults cannot remove, disable, or intercept them).
  - Before offering `"Send a help request"`, require a configured, verified recipient with a tested delivery path. If no verified contact is available (for example, a homeschooled child without a school contact), inform the child BEFORE asking them to write anything and provide an accessible route to help outside Alexandria.
  - Before sending, name the recipient, show what will be sent, and explain that the recipient may involve someone else to help.
  - Track honest delivery states (`waiting_for_connection`, `delivered`, `seen`) updated only when the corresponding real event occurs (clearly label any simulated pilot receipt).
  - Route guardian-addressed help requests with top priority in that guardian's notebook once received; ensure requests addressed solely to an independent contact produce ZERO guardian notifications, payloads, or family-feed entries.
- **Discreet lock-screen notifications** (`src-tauri/src/domain/notification.rs`, `src-tauri/src/notifications/copy.rs`, all 9 `src/locales/*/notifications.json`):
  - Add `GuardianLearningUpdate` (`"You have a learning update."` — no child name, work title, score, or words) and `GuardianSafetyAlert` (conveys urgency for a directly addressed safety alert while keeping the child's words private off the lock screen).
  - Run `npm run generate:notification-vocab`, `npm run generate:tauri-commands`, `npm run i18n:keys`, `npm run i18n:parity`, and `npm run i18n:no-raw-text`.

## Tests

- Rust unit tests & E2E assertions (`guardian_e2e.rs` + `tutoring` + `notifications`): camera/mic start off and tear down on exit; unknown-adult invites blocked and host blocking enforced; guardian cannot remove an independent verified contact; unavailable-contact pre-write gate; real `waiting_for_connection` / `delivered` / `seen` state transitions; independent help request absent from both guardians' payloads, feeds, and notifications; lock-screen copy never embeds child names or words across all 9 locales.
- Vitest tests for safety help composer pre-write gate, room leave/block controls, and discreet notification localization.

## Verification

The seven guardian end-to-end tests passed at integration `533d017f`. An independent recipient on a local network stored a request once across retries and acknowledged it as seen only after opening it. Both linked adults had empty payloads, activity feeds, safety inboxes and notifications, no notebook highlight and no request text in their weekly plans. A separate test exercised help addressed directly to one guardian and room approval on that link.

All 748 frontend tests and 27 schema and pre-handover Rust tests passed. Migration 43 upgraded the preceding schema and kept private safety records outside device sync. The handover and no-contact directory path ran in Chromium and WebKit. The implementation checks also covered 11 feature-enabled tutoring tests, three camera-worker tests and an iOS cross-build check. Media coverage used synthetic inputs. Independent delivery used a fixture organisation with local peers. Physical capture devices and a live organisation pilot remain unverified.
