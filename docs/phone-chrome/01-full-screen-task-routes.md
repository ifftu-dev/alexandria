# Full-screen task routes, no empty band, readable tab labels

Triage: done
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

- [x] Desktop UI at 390×844 and 360×800, light and dark: no app top bar and no tab bar on the player, tutoring call and interview call routes; both present on Home, courses, Settings and classrooms.
- [x] No gap between content and the tab bar on Settings and classrooms: the content's bottom edge meets the tab bar's top edge within 1 px.
- [x] Persistent chrome at or under the budget: browse pages 95 px; the call route 118 px.
- [x] The player footer's bottom edge sits at the viewport bottom (no reserved band).
- [x] Tab labels compute to at least 11 px; the tab bar is no taller than today; the four tabs keep their order.
- [x] A landscape viewport (844×390) on the player and call routes stays within the viewport with no horizontal overflow.
- [x] At 1280×800 the player and call routes keep the top bar and sidebar as before.
- [x] `vue-tsc` and the existing desktop UI suite pass.

## Notes

### 2026-12-05

- **Built (`9987b242`):**
  - Added `src/layouts/shellRoutes.ts` with `isImmersiveRoute` and `isFullScreenTaskRoute` (`learn`, `tutoring-session`, `interview-call`, `interview-session`, `panel-session`).
  - Updated `src/layouts/AppLayout.vue` to hide `AppTopBar` below `md` and omit `MobileTabBar` on full-screen task routes, and to drop `mobile-content-padding` on immersive and full-screen task routes.
  - Moved `MobileTabBar.vue` into flex flow (`relative z-40 shrink-0`) so content above ends flush at its top edge, bumped tab labels to `0.6875rem` (11 px) with `leading-[0.875rem]` and `min-w-0` buttons while keeping total height at 47 px, and adjusted `.mobile-content-padding` (`src/assets/css/main.css`) and narrow-window FAB offsets (`src/components/chat/GlobalChatHost.vue`).
  - Removed the `3.25rem` tab-bar reservation from `src/pages/learn/Player.vue`'s footer and removed double safe-area top padding and `calc(100dvh - 4rem)` from `src/pages/tutoring/Session.vue`.
  - Added the `?screen=app-layout` fixture (`tests/desktop-ui/main.ts`, `motionBackend.ts`), shared box/chrome helpers (`tests/desktop-ui/appShellHelpers.ts`), and `tests/desktop-ui/phone-shell.spec.ts` covering all acceptance criteria across Chromium and WebKit.
- **Deviations:** Two small adjustments in `src/pages/tutoring/Session.vue`'s top bar were needed to meet the 118 px call chrome budget and 844×390 landscape criteria: phone vertical padding trimmed from `py-2.5` to `py-2` (bringing call chrome from 120 px down to 116 px), and header button text labels shifted from `sm:inline` to `lg:inline` so the call header does not overflow horizontally at 844×390 when the desktop sidebar is open.
- **Test evidence:**
  - `npx vue-tsc -b --noEmit` — pass
  - `npm run check:tauri-commands` — pass (572 registered, 518 invoked, 54 allowlisted)
  - `npm run i18n:parity` — pass (8 locales match en, 4403 keys)
  - `npm run i18n:no-raw-text` — pass (222 `.vue` files clean)
  - `npm test` — pass (154 files, 1220 tests)
  - `npx playwright test phone-shell` — pass (46/46 across Chromium and WebKit)
  - `npx playwright test motion-surfaces motion-step4 player-chapter-sheet` — pass (86/86 across Chromium and WebKit)
  - `npx playwright test tests/desktop-ui/motion.spec.ts` — pass (14/14 across Chromium and WebKit)
  - `bash scripts/check-docs.sh` — pass
