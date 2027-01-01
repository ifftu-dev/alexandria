# Workspaces: an app that holds only what you use

Status: draft
Updated: 2027-01-01
Triage: ready-for-agent
Repos: alexandria

A new learner sees a learning app and nothing else. Teaching, family and hiring tools are workspaces that people add when they want them, each with its own colour, menu and start page. Workspaces replace the learner, instructor and guardian modes, and the earlier "Workspaces" feature that grouped courses and goals. The principle is recorded in [ADR 0011](adr/0011-workspaces-are-views.md). It follows [app-size-and-background-spec.md](app-size-and-background-spec.md), and both land before the app store launch.

The owner approved the mocks on 2027-01-01. The answers are in [ticket 01](workspaces/01-mocks.md).

## Problem Statement

- **Everyone sees everything a role brings.** The sidebar is already full for a learner at 1280×800: Classes runs into the skill graph.
- **Modes split one person in two.** A teacher who is also learning, or a parent who teaches, switches the whole app back and forth.
- **A declared role looks like a right.** Route guards read the mode, not what the person may do.
- **The name is taken by something few need.** The current Workspaces feature filters courses, goals and classes by a named group. Goals already group learning around a purpose.

## Solution

| Workspace | Holds | Starting colour |
|---|---|---|
| **Learn** | Home, Learn, Live, Goals, Skills, Discussions, Credentials | The person's highlight colour |
| **Teach** | Course authoring, classes, review inbox, course team, offering tutoring | Amber |
| **Family** | Children, progress, alerts, planner | Teal |
| **Hiring** | Running interviews, reviewing candidates | Sky |
| **Research** | Papers, peer review, journals | Arrives with [its own spec](research-and-peer-review-spec.md) |

Learn is always on. The rest are added from onboarding, Settings or an offer. Applying for jobs and attending tutoring or interviews stay in Learn.

**Where you are.** Opening a screen that belongs to a workspace makes it the current one, and the app takes its colour, menu order, phone tabs and start page. Notifications, Settings, search and profiles belong to no workspace and keep the current one.

**Desktop.** One sidebar. The workspace in use is open; the others stay on one line each.

**Phone.** The first workspace a person adds takes Live's place in Learn's tab bar, and Live moves to More. Other workspaces sit under More and can be pinned. Every other workspace keeps Learn as its first tab, which is the way back.

## User Stories

1. As a new learner, I want to start learning without choosing what kind of person I am, so that setup is short.
2. As a teacher, I want to add Teach once and find my courses, classes and reviews there, so that they are not mixed into my own learning.
3. As a parent who teaches, I want both workspaces in one sidebar, so that I never switch modes.
4. As anyone, I want each workspace to have its own colour, so that I can see where I am without extra controls on screen.
5. As anyone, I want to reorder a workspace's menu, choose its phone tabs and its start page, so that it fits how I work.
6. As an invited reviewer, panelist or assistant, I want to open my task without adding anything, and be offered the workspace if I want it.
7. As a teacher with 30 submissions waiting, I want to see that list when I remove Teach, and still be able to remove it.
8. As someone pairing a phone with a computer, I want to choose which workspaces the phone gets, so that desktop tools do not crowd it.
9. As an app store reviewer, I want instructions for opening every workspace, so that nothing is hidden from me.

## Decisions

Settled with the owner on 2026-12-31.

1. Workspaces are built in. People cannot create their own.
2. All are compiled into the app on all five platforms, and free. Nothing is revealed remotely after review.
3. A workspace changes the view and what downloads. It never grants or removes a right (ADR 0011).
4. Learn is on for everyone and cannot be removed. Every install starts with Learn alone. Onboarding offers the others and can be skipped.
5. The learner menu is Home, Learn, Live, Goals, Skills, Discussions and Credentials. Opportunities and Community are reached from search and More, and can be pinned.
6. The mode switcher goes. The old Workspaces feature goes, with its "All Learning" menu, panel, filters and settings. Nothing is migrated.
7. Adding Teach or Family sets the existing `instructor` or `parent` role underneath, because authoring and child notebooks still read it. Replacing declared roles with facts is separate work and not part of this spec.
8. Colour, menu order, phone tabs and start page belong to each workspace and sync between a person's devices. Which workspaces are added belongs to each device. Theme, text size and accessibility settings stay app-wide. Settings has a Workspaces page, right after Account, where each workspace is added, removed and customized.
9. An invitation or link offers the workspace and never adds it. A link opens its screen whether or not the workspace is added, provided the person has the right to see it.
10. Removing a workspace shows what is pending and never blocks. It deletes no data, and there is no "delete all workspace data".
11. Pairing a device offers the person's workspaces: ticked between two devices of the same kind, unticked between a phone and a computer.
12. Research stays out of the app until it works. No placeholder appears.
13. CI fails when a screen or navigation entry does not name its workspace or `core`.
14. This covers today's channels: App Store, Google Play, and direct downloads for Android, macOS, Windows and Linux.

## Implementation notes

- **One registry.** `src/workspaces/registry.ts` lists each workspace: id, icon, default colour, destinations, default menu, default phone tabs, default start page. `NAV_DESTINATIONS` in `useNavigationLayout.ts` swaps its `roles` list for one `workspace`, and every route in `src/router/index.ts` gains `meta.workspace`. Make the field required in the route type so `vue-tsc` is the check; a Vitest case covers lazily added routes.
- **Settings.** New keys: `workspace.added` (device, list of ids), `workspace.current` (device), `workspace.accents` (sync, by workspace). `nav.mobile_tabs`, `nav.desktop_layout` and `nav.topbar_pinned` keep their shape and are keyed by workspace instead of role. The start page becomes one synced value per workspace for desktop and one for phones, replacing `nav.landing_page*`. Remove `workspaces.list`, `workspaces.active_id` and `ui.active_mode`.
- **Colour.** `ui.accent` stays and means Learn. `[data-mode]` styling in `main.css` becomes `[data-workspace]` and sets the accent tokens, so components need no change. Every default and every selectable colour must pass the existing contrast tests in both themes.
- **Composable.** Replace `useMode` with `useWorkspace` (current, added, add, remove, open). Callers of `isInstructorMode` and `isGuardianMode` ask either "which workspace is this screen in?" or "may this person do this?"; each call site is decided, not search-and-replaced.
- **Guards.** `requiresInstructorMode` goes. Each of those routes states the right it needs, and the backend command behind it is the real check. `/interviews/*` is Hiring and no longer depends on the instructor role.
- **Automation rules** are bounded by role and trigger (`automation.rs`). They keep working, because the role is still set underneath.
- **Words.** Nine locales. "Mode" strings go; workspace names are single words where the language allows.

## Testing

- Vitest: adding, removing and switching; layout and colour per workspace; the registry covers every route and destination.
- Playwright, at phone 360 and desktop 1280 in both themes: a Learn-only person, one with every workspace, the sidebar at 1280×800 without overflow, a link into a workspace that is not added, removal with pending work.
- Rust: settings scopes, and a test that no command reads a workspace setting.
- By hand on a real iPhone, Android phone and Mac: pairing in both directions, and a cold start into each start page.

## Tickets

- [01 Mocks](workspaces/01-mocks.md) (owner sign-off)
- [02 Remove the old Workspaces feature](workspaces/02-remove-old-workspaces.md)
- [03 Registry, settings and the ownership check](workspaces/03-registry-and-settings.md)
- [04 Sidebar, top bar and colour](workspaces/04-desktop-shell.md)
- [05 Phone tabs and More](workspaces/05-phone-shell.md)
- [06 Routes say what right they need](workspaces/06-route-rights.md)
- [07 Hiring becomes a workspace](workspaces/07-hiring.md)
- [08 Adding, offering and removing](workspaces/08-add-offer-remove.md)
- [09 Onboarding and pairing](workspaces/09-onboarding-and-pairing.md)
- [10 Personalization per workspace](workspaces/10-personalization.md)
- [11 Free plugins, docs and store notes](workspaces/11-docs-and-store-notes.md)

02 ships alone. 03 to 10 ship as one release, because half of them would leave two navigation systems in the app.

## Out of scope

- Replacing declared roles, and guardian controls over workspaces. Specified separately.
- School-managed devices. The setting that lists allowed workspaces waits for that work.
- Exporting courses for offline use. Gets its own spec next.
- Third-party workspaces, and packaging for the Mac App Store, Microsoft Store, Flathub, Snap or F-Droid.
