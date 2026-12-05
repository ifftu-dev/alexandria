# The phone top bar, with Settings using it

Triage: ready-for-agent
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

- [ ] Desktop UI at 390×844 and 360×800, light and dark, on the ticket 01 fixture: every top-bar control's box is at least 44×44 px; Back is absent at the four tab roots and present on a course page and a Settings section; Forward and the theme switch are absent from the bar and reachable inside the avatar menu.
- [ ] Settings, one section: persistent chrome at or under 95 px, the section title in the top bar, no second header, and Back returns to the section list. Settings, section list: at or under 163 px.
- [ ] In instructor mode the mode badge is visible and a long title ends in an ellipsis on one row.
- [ ] With a long title at a 200% root font size the bar is one row and no control boxes overlap.
- [ ] In a right-to-left locale Back sits at the start edge and every control is within the viewport.
- [ ] On a machine-translated locale the review banner is visible below the bar.
- [ ] The search icon opens full-screen search.
- [ ] At 1280×800 Forward, the theme menu and the Alpha badge are in the bar as today.
- [ ] `vue-tsc` and the desktop UI suite pass.
