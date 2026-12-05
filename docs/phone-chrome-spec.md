# Phone chrome and content navigation

Status: draft
Updated: 2026-12-05
Triage: ready-for-agent
Repos: alexandria

On phones the app's own bars take less of the screen, lessons become a full-screen task with a reading mode, and moving through a course gets resume, a working Back and light haptics. Background and sources: [mobile-chrome-research.md](mobile-chrome-research.md). Motion rules that bind this work: [motion-design-spec.md](motion-design-spec.md).

## Problem Statement

A learner on a phone gives too much of the screen to the app and too little to the lesson.

- **Lessons lose a third of the screen.** The lesson player stacks the app top bar, its own header, its footer and the tab bar: 203 px of chrome. On a 390×844 phone the lesson gets about 65% of the height.
- **Settings and calls lose more.** Settings, classrooms and live calls show a second header and leave an empty 89 px band above the tab bar. A Settings section spends 245 px on chrome, the section list 308 px, a live call 302 px or more.
- **The top bar is crowded and its buttons are small.** Back, Forward, an Alpha badge, search, the bell, a theme menu and the avatar share 48 px of height, with 36×32 px targets, below both platforms' minimums.
- **The same thing is shown several times.** Back appears in the top bar and again in page headers. Course progress appears three times in the player; the lesson title twice.
- **Floating buttons collide.** In a lesson with a course tutor, the tutor button's computed position sits over Next.
- **Moving through a course is fragile.** Changing lesson does not update the URL, so Back on Android leaves the player from any lesson and a shared link cannot point at a lesson. Reopening a course lands on the first incomplete lesson, not where the learner was, and never at the place they were reading.
- **Old Android phones get no safe-area values.** The mobile build guide says the Android shell supplies the inset variables, but nothing sets them, so WebViews that report zero insets draw under the camera cutout and gesture bar.
- **Nothing responds to touch.** There are no haptics anywhere.

## Solution

Two stages, shipped as separate pull requests.

**Stage 1: compact static bars.** No scroll behaviour, only less chrome.

- The phone top bar holds a title, a search icon, the bell and the avatar. Back shows only when the page is deeper than a tab root. Forward, the theme switch and the Alpha badge move into the avatar menu.
- The lesson player, live calls and interview calls are full-screen tasks: the app top bar and the tab bar are not shown. The player keeps one header and one footer.
- Settings uses the app top bar for its section title and Back, and the empty band above the tab bar goes away on Settings, classrooms and calls.
- The chat button floats on browse pages and sits inside the footer in the player. Nothing floats over a lesson.
- The current lesson is in the URL. Back leaves the player to the course page in one step.
- Android phones with older WebViews get correct safe-area insets from the native shell.

**Stage 2: reading mode and delight.**

- In text lessons the header and footer hide while the learner reads down, and return on a tap or any scroll up. A thin progress rail stays.
- A course reopens at the last lesson the learner had open, on any of their devices, and at the place they were reading on this device.
- A light haptic marks lesson completion and tab changes, with one switch under Motion.

The four tabs do not change. Nothing hides on scroll outside text lessons.

## User Stories

1. As a learner on a phone, I want lessons to use nearly the whole screen, so that I read more and scroll less.
2. As a learner, I want the app top bar and tab bar gone while I am in a lesson, so that the lesson is the only thing in front of me.
3. As a learner, I want one clear way out of a lesson, so that hiding the tab bar never leaves me lost.
4. As a learner, I want one progress display in the player, so that I am not shown the same number three times.
5. As a learner, I want the lesson title once, in the header, and a tap on it to open the course outline, so that I can jump to another lesson.
6. As a learner reading a text lesson, I want the header and footer to slide away as I read down, so that only the text remains.
7. As a learner reading, I want a tap on the text area or any scroll up to bring the controls back, so that I never hunt for them.
8. As a learner, I want the controls back by themselves when I reach the end of a lesson, so that Next is there when I need it.
9. As a learner, I want a thin progress rail to stay while the bars are hidden, so that I still know where I am in the course.
10. As a learner watching a video, taking a quiz or using a code or chart plugin, I want the controls to stay put, so that nothing moves while I interact.
11. As a learner in an assessment, I want the screen to behave exactly as before, so that nothing about an attempt changes.
12. As a learner on a browse page, I want a top bar with only a title, search, notifications and my avatar, so that it is easy to read and easy to hit.
13. As a learner, I want every top-bar button to be at least 44 px, so that I do not mis-tap.
14. As a learner at a tab root, I want no Back button, so that the bar does not offer a control that does nothing.
15. As a learner deeper in the app, I want Back in the same place on every page, so that I always know how to return.
16. As a learner, I want the theme switch in the avatar menu, so that I can still change theme on a phone.
17. As a tester, I want the Alpha label and Forward in the avatar menu, so that they remain reachable without costing bar space.
18. As an instructor or guardian, I want my mode to stay visible on a phone, so that I know which mode I am acting in.
19. As a learner, I want the same four tabs as today, so that nothing I know has moved.
20. As a learner in Settings, I want the section title and Back in the app top bar, so that the section does not carry a second header.
21. As a learner in Settings, a classroom or a call, I want no empty band above the tab bar, so that the space goes to content.
22. As a classroom member, I want the message list and composer to reach the tab bar, so that I see more of the conversation.
23. As a learner in a live tutoring call, I want the app bars gone, so that video and call controls fill the screen.
24. As a candidate or interviewer in an interview call on a phone, I want the same full-screen treatment, so that the call is not squeezed between app bars.
25. As a person in a call, I want a clear Leave control and system Back to ask before leaving, so that I do not drop a call by accident.
26. As a learner on a browse page, I want the chat button floating in a corner, so that help is one tap away.
27. As a learner in the player, I want chat as a footer button, so that it never covers Next or the lesson.
28. As a learner in a course with a tutor, I want the tutor entry in the footer too, so that no button overlaps another.
29. As an Android user, I want system Back to close an open sheet first, so that Back does what I see.
30. As an Android user in a lesson, I want system Back to take me to the course page, so that I do not fall out of the app.
31. As an iOS user, I want a visible Back control wherever I can go back, so that I do not depend on a gesture.
32. As a learner, I want the lesson I am on in the URL, so that a shared link or a restored session opens that lesson.
33. As a learner, I want Next and Previous buttons to be the way between lessons, so that a sideways swipe in a code block or chart never changes lesson.
34. As a learner returning to a course, I want it to open at the last lesson I had open, so that I continue where I stopped.
35. As a learner with two devices, I want the last lesson to follow me, so that my tablet opens where my phone left off.
36. As a learner, I want a text lesson to reopen at the place I was reading on this device, so that I do not scroll to find it.
37. As a learner, I want my reading position kept on this device only, so that it is not sent anywhere.
38. As a learner, I want Home's continue action to use the same resume point, so that both entries agree.
39. As a learner, I want a light haptic when I complete a lesson, so that completion feels acknowledged.
40. As a learner, I want a light tick when I change tab, so that the tab bar feels responsive.
41. As a learner who dislikes vibration, I want one switch to turn haptics off, so that the phone stays still.
42. As a learner whose phone has system haptics off, I want the app to stay silent, so that it respects my device setting.
43. As a learner on an Android 9 phone, I want content clear of the camera cutout and gesture bar, so that nothing is cut off.
44. As a learner with three-button navigation, I want the tab bar and footers above the system bar, so that I can press them.
45. As a learner holding the phone in landscape, I want the side insets respected and the same bar rules, so that content is not hidden by the cutout.
46. As a learner in landscape, I want reading mode to work the same way, so that the short screen is used for text.
47. As a learner who uses large text, I want bars to grow with the text and titles to truncate, so that nothing overlaps or wraps into a second row.
48. As a learner, I want tab labels at 11 px or larger, so that I can read them.
49. As a screen-reader user, I want hidden bars to stay reachable by focus and to reappear when focus enters them, so that reading mode never removes controls from me.
50. As a screen-reader or switch user, I want a focusable "Show controls" on the progress rail, so that a tap on empty text is never the only way.
51. As a keyboard user on a tablet with a keyboard, I want the arrow-key lesson shortcuts to keep working, so that nothing regresses.
52. As a learner with Reduced or Off motion, I want bars to appear and disappear without animation, so that the setting is honoured.
53. As a learner typing in a note or answer field, I want the controls to stay visible while the field has focus, so that the screen does not shift under the keyboard.
54. As a learner who reads right to left, I want Back, the chat button and the footer order mirrored, so that the layout matches my language.
55. As a learner in dark mode, I want every bar, rail and sheet to use the dark tokens, so that nothing flashes light.
56. As a learner on a machine-translated locale, I want the review banner to keep working with the smaller top bar, so that I still see the notice.
57. As a desktop user, I want nothing in this work to change my layout, so that the pass is phone-only.
58. As a maintainer, I want the chrome height of each screen asserted in tests, so that a later change cannot quietly add a bar back.
59. As a maintainer, I want the build guide's claim about safe-area variables to be true, so that the document and the code agree.

## Implementation Decisions

### Height budget (acceptance numbers)

Persistent app chrome in px at phone width, excluding system insets. Figures are computed from the stylesheets at a 16 px root, not measured on a device; tests assert the targets as upper bounds.

| Screen | Today | Stage 1 | Stage 2, while reading |
|---|---|---|---|
| Browse pages (Home, courses, credentials, notifications, skill graph) | 95 | 95 | 95 |
| Lesson player, course | 203 | 105 | 4 |
| Lesson player, tutorial | 144 | 105 | 4 |
| Settings, section list | 308 | 163 | 163 |
| Settings, one section | 245 | 95 | 95 |
| Live call or interview call | 302 or more | 118 | 118 |

### Shell

- "Phone" means the existing phone layout: the width at which the tab bar shows. Desktop and tablet-width layouts do not change.
- The app shell gets one rule for full-screen task routes: the lesson player, the live tutoring call, and the interview call screens for both roles. On phones these routes render without the app top bar and without the tab bar, and own their safe-area padding once.
- Routes that manage their own scrolling (Settings, classrooms, calls) stop receiving the end padding meant for scrolling pages. Each either clears the tab bar exactly or has no tab bar.
- The call page stops adding safe-area padding a second time and stops sizing itself from the viewport height; it fills the space the shell gives it. The call's own header and controls (the 118 px) are laid out by the interviews visual pass spec; this spec owns only the shell around them.
- Classrooms keep both app bars and lose the band.

### Phone top bar

- Contents, start to end: Back (only when deeper than a tab root), title, search icon, bell, avatar. The bar stays 48 px tall; every control has a hit area of at least 44×44 px.
- The title comes from the route. It truncates; it never wraps. The Instructor or Guardian badge stays and the title gives way to it.
- Search is an icon that opens the existing full-screen search.
- Forward, the theme switch and the Alpha badge move into the avatar menu on phones. Desktop keeps them where they are.
- Settings supplies its section title and its Back target to the top bar and drops its own section header. The section list keeps its search field.

### Tab bar

- The four tabs, their order and their destinations do not change. Labels are at least 11 px. The bar's height does not grow.

### Lesson player

- One header, 56 px: leave to the course page, the lesson title (opens the outline sheet), and a single progress display. One footer, 49 px: Previous, the centre action, Next or Finish.
- The element header's duplicate title and progress are removed on phones; type badge and skill chips stay in the scrolling content.
- No button floats over the player. Chat is a footer button. Where a course enables the tutor, its entry is a footer button too. If the row cannot hold 44 px targets at 360 px wide, Feedback moves into the outline sheet first.
- Changing lesson replaces the current history entry with one that names the lesson, so the URL always identifies the lesson and Back leaves the player in one step. Entering with a lesson in the URL opens that lesson.
- No swipe between lessons. Left and Right arrow keys keep working.
- On Android, system Back closes an open sheet (outline, chat, tutor) first, then leaves the player to the course page. The back handler is registered only while there is something to close, so the system's own back animation still runs elsewhere. In a call, Back asks before leaving.

### Reading mode (stage 2)

- Applies only to text lessons, on phones. Video, quiz, plugin and package lessons, assessments and every other screen keep static chrome.
- The header and footer hide after the learner scrolls down past a small threshold, and return on any scroll up, on a tap in the reading area that is not on a link, control or text selection, at the end of the lesson, and whenever focus moves into them.
- Chrome stays shown while a text field has focus or the keyboard is open, and on entry to every lesson.
- A 4 px progress rail stays at the top. It is focusable and labelled as the way to show the controls.
- Hidden bars stay in the accessibility tree and in the tab order. Hiding is a transform, not removal.
- One scroll listener on the lesson's own scroller, throttled to animation frames. No CSS scroll timelines: the minimum iOS version lacks them.
- Transitions use the motion tokens and snap under Reduced and Off.

### Resume (stage 2)

- The enrolment record carries the last lesson opened. Enrolments already sync between a learner's paired devices, so the last lesson follows them; the newer write wins. No new synced table.
- The player opens, in order of preference: the lesson named in the URL, the last lesson opened, the first incomplete lesson, the first lesson. Home's continue action uses the same order.
- Reading position (how far down a text lesson) is stored per course and lesson in a device-only, per-profile store outside the sync allow-list. It is restored once the lesson's content has laid out, and cleared when the lesson is completed.
- The project is pre-launch: the schema changes ship without a data migration for old rows.

### Haptics (stage 2)

- The official Tauri haptics plugin, on iOS and Android only. Two events: a success notification on lesson completion, a selection tick on tab change. Nothing else vibrates.
- One device-scoped setting, on by default, shown as a switch in the Motion settings on phones and absent on desktop. The device's own system haptics setting still decides whether anything is felt.
- Haptics are independent of the motion level: Reduced motion does not silence them; the switch does.

### Safe areas

- The Android shell reads the window insets and sets the four inset variables the stylesheet already prefers, on start and whenever insets change (rotation, navigation mode). The minimum Android version does not rise.
- iOS keeps using the WebView's own environment values. The mobile build guide's description becomes true and needs no rewording beyond a check.

## Testing Decisions

A good test here checks what a person on a phone would see or be unable to do: a bar's height, a control's position, where Back lands. It does not check class names, component structure or which function hid a bar.

- **Desktop UI suite** (Playwright, Chromium and WebKit, production components over the stubbed backend fixture) is the main seam, at 390×844 and 360×800, in light and dark:
  - chrome height per screen at or under the budget table, measured from rendered boxes;
  - no app top bar and no tab bar on the player and call routes; both present on browse pages, Settings and classrooms;
  - no gap between content and the tab bar on Settings and classrooms;
  - top-bar controls at least 44×44 px, Back absent at tab roots, Forward and theme inside the avatar menu;
  - the chat and tutor entries never intersect Next, Previous or the centre action;
  - the URL names the lesson after Next, and Back from any lesson lands on the course page;
  - reading mode: bars hidden after scrolling down in a text lesson, shown again after scroll up, tap, focus and end of lesson; never hidden in a quiz, video or plugin lesson; no animation under Reduced and Off;
  - a right-to-left locale and a landscape viewport stay within the viewport with no overlap.
  - Prior art: the player chapter-sheet test (phone and narrow desktop boxes), the controls and confirm-dialog tests (viewport sizes, rendered pixels in both themes), the motion tests (Reduced and Off at 390×844), the personal atlas tests (right-to-left page within the viewport, touch and mobile emulation).
- **Rust command tests** (in-memory database plus migrations): the resume order; the last lesson travelling through enrolment sync and the newer write winning; reading position absent from everything sync sends. Prior art: the sync allow-list test, the settings sync end-to-end test, and the registry test that pins the motion preference to device scope (the haptics setting gets the same test).
- **Vitest** only for logic with no screen: the reading-mode state rule (given scroll direction, focus, keyboard and lesson type, are bars shown) and the haptics setting gate. Prior art: the motion and keyboard-shortcut composable tests.
- **Manual device checklist**, not automated: real safe-area insets on a notched iPhone and on an Android phone with gesture and three-button navigation, an Android 9 emulator image for the inset fallback, haptics on both platforms, system Back and its animation on Android, the keyboard with reading mode, and landscape. Checked on the iOS simulator and Android emulator first, then a real-phone pass by the owner before each stage merges.

## Out of Scope

- Hiding the top bar or tab bar on scroll anywhere outside text lessons.
- Changing which tabs exist, their order or their names.
- Swipe between lessons, an iOS edge-swipe back gesture, pull-to-refresh.
- Lesson-change transitions and View Transitions.
- Scroll restore on browse pages and lists.
- The call screen's own header, stage and controls, and anything else in the interviews visual pass.
- Locking app navigation during an assessment attempt.
- The first-screen weight of individual pages, such as the headings above the skill graph.
- Android keyboard viewport handling, the Android status bar's visibility, and moving to a newer Tauri release for predictive back.
- Any desktop layout change.

## Further Notes

- Mocks for both stages (phone, light and dark) were reviewed with the research; per the project's working rules, updated mocks are shown again before each stage is built.
- The research computed every size from source. The live-call height, the tutor button overlap and the search overlay's top edge under a Dynamic Island are the three figures most likely to differ on a device; check them first.
- Whether the haptics plugin builds on the repository's pinned Rust toolchain, and whether it stays silent when Android's system haptics are off, were not verified. If either fails, haptics ship on the platform where they work and the switch is hidden elsewhere.
- Hiding the tab bar in the player follows the platform guidance's exception for full-screen tasks; the clear leave control in the header is what makes it acceptable. Do not remove it to save space.
- The footer arrangement with chat, tutor and Feedback at 360 px is the tightest layout in this spec and should be the first thing mocked.

## Tickets

| Ticket | Repos | Title |
|---|---|---|
| [01](phone-chrome/01-full-screen-task-routes.md) | alexandria | Full-screen task routes, no empty band, readable tab labels |
| [02](phone-chrome/02-phone-top-bar.md) | alexandria | The phone top bar, with Settings using it |
| [03](phone-chrome/03-player-header-and-footer.md) | alexandria | One player header and footer, with chat and tutor in the footer |
| [04](phone-chrome/04-lesson-url-and-system-back.md) | alexandria | The lesson in the URL, and system Back |
| [05](phone-chrome/05-android-safe-area-insets.md) | alexandria | Android safe-area insets from the native shell |
| [06](phone-chrome/06-stage-1-phone-pass.md) | alexandria | Stage 1 real-phone pass |
| [07](phone-chrome/07-reading-mode.md) | alexandria | Reading mode in text lessons |
| [08](phone-chrome/08-resume-last-lesson.md) | alexandria | Resume at the last lesson, on every device |
| [09](phone-chrome/09-reading-position.md) | alexandria | Reading position on this device |
| [10](phone-chrome/10-haptics.md) | alexandria | Haptics for lesson completion and tab changes |
| [11](phone-chrome/11-stage-2-phone-pass.md) | alexandria | Stage 2 real-phone pass |
