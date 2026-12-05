# Full-screen task routes, no empty band, readable tab labels

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: docs/phone-chrome-spec.md

Spec: Shell; Tab bar; Height budget (browse and call rows); Testing Decisions → Desktop UI suite.

## What to build

- `AppLayout` gets one rule for full-screen task routes: `learn`, `tutoring-session`, `interview-call`, and the interviewer and panel call routes (`interview-session`, `panel-session`). At phone width (where `MobileTabBar` shows) these render without `AppTopBar` and without `MobileTabBar`, and own their safe-area padding once. Desktop and tablet widths do not change. The interviews visual pass spec's slice 1 also adds the interviewer and panel routes to the shell's immersive set: whichever lands second merges into one list.
- Routes that manage their own scrolling (Settings, classrooms, calls) stop receiving `mobile-content-padding`. Each clears the tab bar exactly or has none, so the 89 px band goes. Classrooms keep both app bars; the message list and composer reach the tab bar. Fix it in the shell, not page by page.
- The player footer in `Player.vue` stops reserving 3.25rem for a tab bar it no longer has and clears only the bottom inset. The rest of the player's chrome is ticket 03.
- The tutoring `Session.vue` stops adding safe-area padding a second time and stops sizing itself with `calc(100dvh - 4rem)`; it fills the space the shell gives it. The call's own header and controls belong to the interviews visual pass and stay as they are.
- `MobileTabBar` labels are at least 11 px. The bar does not grow taller; the four tabs, their order and their destinations do not change.
- Test fixture: a desktop UI screen that mounts the real `AppLayout` (top bar, tab bar, chat host) over the stubbed backend, serving the routes the motion-surfaces screen serves plus the call routes, and a helper that measures persistent chrome from rendered boxes. Tickets 02, 03, 04 and 07 reuse both.

## Acceptance criteria

- [ ] Desktop UI at 390×844 and 360×800, light and dark: no app top bar and no tab bar on the player, tutoring call and interview call routes; both present on Home, courses, Settings and classrooms.
- [ ] No gap between content and the tab bar on Settings and classrooms: the content's bottom edge meets the tab bar's top edge within 1 px.
- [ ] Persistent chrome at or under the budget: browse pages 95 px; the call route 118 px.
- [ ] The player footer's bottom edge sits at the viewport bottom (no reserved band).
- [ ] Tab labels compute to at least 11 px; the tab bar is no taller than today; the four tabs keep their order.
- [ ] A landscape viewport (844×390) on the player and call routes stays within the viewport with no horizontal overflow.
- [ ] At 1280×800 the player and call routes keep the top bar and sidebar as before.
- [ ] `vue-tsc` and the existing desktop UI suite pass.
