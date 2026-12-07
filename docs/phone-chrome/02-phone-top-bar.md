# The phone top bar, with Settings using it

Triage: done
Type: task
Repos: alexandria
Part of: docs/phone-chrome-spec.md
Blocked by: docs/phone-chrome/01-full-screen-task-routes.md

Spec: Phone top bar; Shell (Settings); Height budget (Settings rows); Testing Decisions → Desktop UI suite.

## What to build

- `AppTopBar` at phone width holds, start to end: Back, a title, a search icon, the bell and the avatar. The bar stays 48 px tall at the default text size; every control has a hit area of at least 44×44 px.
- Back shows only when the page is deeper than a tab root (the four `MobileTabBar` destinations). The search icon opens the existing full-screen `OmniSearch`.
- The title comes from the route. It truncates and never wraps. The Instructor or Guardian badge stays and the title gives way to it. At large text sizes the bar grows rather than wrapping into a second row.
- Forward, the theme menu and the Alpha badge move into the avatar menu at phone width. Desktop keeps them where they are.
- A page can supply its own title and Back target to the top bar (a composable with module-level state behind `readonly()`). Settings uses it for its section title and its Back to the section list, and drops `settings-section-header` on phones. The section list keeps its search field.
- The unreviewed-locale banner still shows below the bar.
- New strings go in every locale catalog.

## Acceptance criteria

- [x] Desktop UI at 390×844 and 360×800, light and dark, on the ticket 01 fixture: every top-bar control's box is at least 44×44 px; Back is absent at the four tab roots and present on a course page and a Settings section; Forward and the theme switch are absent from the bar and reachable inside the avatar menu.
- [x] Settings, one section: persistent chrome at or under 95 px, the section title in the top bar, no second header, and Back returns to the section list. Settings, section list: at or under 163 px.
- [x] In instructor mode the mode badge is visible and a long title ends in an ellipsis on one row.
- [x] With a long title at a 200% root font size the bar is one row and no control boxes overlap.
- [x] In a right-to-left locale Back sits at the start edge and every control is within the viewport.
- [x] On a machine-translated locale the review banner is visible below the bar.
- [x] The search icon opens full-screen search.
- [x] At 1280×800 Forward, the theme menu and the Alpha badge are in the bar as today.
- [x] `vue-tsc` and the desktop UI suite pass.

## Notes

### 2026-12-05

- `db2d0920` adds the compact bar, localized route titles, course titles and section-specific Back targets. The four tabs and the bar share the same destinations. A direct link with no app history uses its page's Back target or Home. An individual plugin's settings return to the Plugins section.
- The shell fixture uses browser history and persisted theme, language and mode settings. Playwright reproduced Back on Home, the missing account-menu controls and section title, and WebKit's 58 px search field before the fixes.
- All 30 ticket cases passed across Chromium and WebKit after the fixes. They cover both phone sizes and themes, 44 px controls, the 48 px bar, Settings budgets of 95 and 163 px, focus, Forward, search, 200% text, Urdu, the translation notice and the 1280 px desktop bar. All labels use existing catalog entries.
- `307e87fe` aligns the existing dialog fixture with the shell by keeping the tab bar below the scroller. The backdrop regression passed in both engines.
- `npx vue-tsc -b --noEmit`, `npm run check:tauri-commands`, `npm run i18n:parity` and `npm run i18n:no-raw-text` passed. Two atlas files needed a longer timeout on this host. The complete rerun with `npm test -- --maxWorkers=2 --testTimeout=30000` passed all 1,220 tests across 154 files.
- The complete desktop UI run (`npm run test:desktop-ui -- --workers=3 --retries=1 --max-failures=1`) exited successfully. Playwright reported 925 passed, 5 passed on retry and 4 skipped. All 30 top-bar cases passed on their first attempt.
