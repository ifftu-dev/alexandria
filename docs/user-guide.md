# User guide: profiles, onboarding and your data

Status: live
Updated: 2027-01-01

How to set up Alexandria for the first time, share a device between several
people, and find or remove your data. How profiles are isolated internally is
in [multi-user profiles](multi-user-profiles.md).

> Alexandria is alpha software. Do not use it with real credentials, real
> funds or sensitive data.

## First-time onboarding

1. Launch the app and choose **Get started**, or **I have a recovery phrase**
   to restore a wallet you already have.
2. **About you**: give your name, birthdate and a public username. The birthdate
   stays on the device and is never published. If you are under 18 you will be
   asked to invite a guardian at the end.
3. **What else will you do here?** Learning is always there. Add **Teach**,
   **Family** or **Hiring** if you need them, or skip; see
   [Workspaces](#workspaces).
4. **Make it yours**: pick a picture, theme, highlight and text size. You can
   change them later in Settings.
5. Set a **wallet password** of at least 12 characters. It locks this wallet
   (the profile's vault) on the device.
6. A 24-word BIP-39 recovery phrase is generated (CIP-1852 derivation), and
   payment and stake addresses are derived (preprod testnet).
7. **Back up the recovery phrase.** It is the identity and wallet for this
   profile. Phone backups do not include your wallet or learning data, so the
   phrase is the only way to restore this identity if the phone is lost.
8. You then reach **Goals and skills**, one optional step. Pick goals
   (exams, jobs, school subjects or topics; search, filter or take a
   suggestion; a job description can still be pasted). Below the goals, add what
   you already know: a resume, transcript or certificate is read on the
   device, or pick skills by hand. Picked skills are self-reported until an
   assessment verifies them. Under-13s see school, exam and topic goals,
   tap-to-pick skills and a report card option.
9. The P2P node starts and connects to the network.

What happens next depends on your age and the workspaces you added:

| You | Where you land |
|---|---|
| Minor (under 18) | A holding screen with a single-use, seven-day invite code. A parent installs Alexandria on **their own device**, adds the **Family** workspace and enters the code. An activation tracker on both devices shows each person, whether their device is open now, the four steps (code made, guardian adds you, you say yes, linked) and whose turn it is. You check that both screens show the same three pictures and say yes; linking then finishes in a few seconds while both devices are open. You can leave the page and finish later |
| Added Teach | Learn opens first, with **Teach** in the same menu: the course composer, classes and the review inbox. A new course starts **blank**, **from an outline** (paste headings), by **importing a package**, or **from a tutorial** you made. To add someone to a teaching team or classroom, search names and @usernames of public profiles; a private profile is added by pasting its ID or invite link. IDs are not shown on screens; **Copy ID** is in each team member's ⋯ menu |
| Added Family | Learn opens first, with **Family** in the same menu, showing each linked child's activity. A link still in progress shows the same activation tracker on the **Notebooks** tab |

Later launches open the **profile picker**: every wallet on the device as a
round avatar, a child's wallet labelled. Pick one and enter its password.

### Guided tour

The first time you open Learn, Teach or Family, a short tour points at the real
controls. If you added workspaces during setup, you choose which one to see
first. Arrow keys step through it and `Esc` closes it. Replay it from
**Help**: the **?** in the desktop top bar, or **Help and safety** in the
profile menu.

## Workspaces

A workspace is a set of screens for one kind of work. **Learn** is always on.
Add the others when you need them:

| Workspace | What it holds |
|---|---|
| **Learn** | Home, courses, live sessions, goals, skills, discussions and credentials |
| **Teach** | Your courses, classes and tutoring, the review inbox and your teaching team |
| **Family** | Your children's notebooks, progress, alerts and the week planner |
| **Hiring** | Interviews you run, and candidate reviews |

- **Add or remove one** in **Settings → Workspaces**. Before it removes one,
  the app lists what is waiting for you there. Removing deletes nothing and you
  still get its notifications; adding it again brings back its colour and menu.
- **Move between them** from the sidebar on a computer, or from the tab bar and
  **More** on a phone. `Cmd/Ctrl + Shift + M` goes to the next one. Each has
  its own highlight, so you can see where you are.
- **Customize one** in **Settings → Workspaces → Customize**: its highlight,
  menu order, phone tabs, pinned shortcuts and start page.
- **Invitations and links open either way.** If a screen belongs to a workspace
  you have not added, it opens and offers to keep that workspace in your menu.
- **Each device has its own list.** Highlights and menus follow you to all your
  devices. After you pair two devices, the app offers the workspaces the other
  one has.

Applying for jobs, attending an interview and joining tutoring all stay in
Learn. Adding a workspace changes your menu. It never gives you access to
somebody else's work.

## Switching users

- **Avatar menu** (top right) → **Switch user** locks the current profile and
  returns to the picker.
- **Keyboard:** `Cmd/Ctrl + Shift + U` from anywhere.
- **Add another profile** from the picker's **Add wallet** tile. It runs
  onboarding again with a new name and password.

Each profile is fully isolated: its own vault, encrypted database, content
cache, plugins and network identity. Switching shuts the current profile's
services down and starts the next one's; any live tutoring session ends.

To use the same identity on another device, restore the recovery phrase into a
new profile on that device. It appears to the network as a separate peer.

Moving to a new phone works the same way: phone backups and phone-to-phone
transfers leave Alexandria's data out. Before you give up the old phone, sync
the two and export anything else you want to keep. Work that was never synced
or exported stays on the old phone.

## Home

Home's learning sections are **Courses** and **Tutorials**, the ones you have
started first. Every cover shows the item's length; a started one shows a
progress bar and how much time is left, and the resume banner shows the next
lesson. Course, discussion, classroom and tutoring cards name who teaches,
wrote, runs or hosted them; a private profile is named by its display name,
never its username.

Lengths come from the lessons: a recorded length wins. Otherwise text is
estimated at 200 words a minute (300 characters a minute for Chinese, Japanese
and Korean) and quizzes at one minute per multiple-choice question and five per
written answer. Any other lesson gets a fixed allowance: 5 to 15 minutes by
type (8 for text without an estimate). Each lesson counts at least one minute.
Progress is the time of the lessons you have completed over the total, rounded
down and shown between 1% and 99% until you finish. Watch time is not recorded,
so a single-video tutorial goes from 0% to 100%.

Home's header has a **+ New** menu (a bottom sheet on phones) and a gear for
**Customize Home**. On desktop, your skill graph is pinned at the foot of the
sidebar; the arrow folds it.

On a phone, the switch beside **Courses** shows the cards side by side or
stacked. In **Settings → Personalization**, the progress bar colour is on the
**Home** tab and where chat opens on a phone is on the **Navigation** tab (see
[settings](settings.md#home-and-navigation)).

## My notebook

In your learner profile, open **My Learning** and choose **My notebook**.
To save a recall question, choose **Open my notebook for this lesson** from
a lesson outside an assessment. It opens the same notebook with that lesson
selected. Write your question under **Ask me again** and choose **Save**.
Later, try answering aloud, reopen the lesson by its title, and choose **Keep
for next time** or **Retire question**. Recall questions stay on this device.
Anyone who can unlock your profile here can read them.

Under **Show my work**, choose one saved note, earlier attempt score, drawing,
or response to a lesson or family activity. For example, choose **Ask for help**
on a lesson and add the words you want the adult to see. Select the linked
adults by name, choose **Preview for each adult**, and check each preview.
Choose **Send to selected adults** to queue that one item for those adults.

Under **Who can see this?**, choose **Pause updates** beside one adult to
preview their notice and the number of pending routine updates to discard.
Confirm to stop routine updates and queue the pause notice for that adult.
Your optional reason stays on this device. The adult keeps earlier deliveries,
and you can still select them for a one-time share.
**Resume updates** queues a notice and starts routine updates for new work
only. Other adults keep their own settings.

If you have linked adults, **Who can see this?** appears before the first
question of an enrolled quiz or assessment. Review the example result. Clear
any adult you want to leave out, then choose **Continue** to lock the audience
for that attempt. Individual answers, personal practice and retries stay out
of routine updates.

## Online status

A small dot on someone's avatar shows whether they are on Alexandria:

| Dot | Meaning |
|---|---|
| Green | **Open now**: Alexandria is on their screen and they are online |
| Amber | They left within the last hour, or were **Seen recently**. A dot turns amber within seconds of someone leaving |
| Grey | They were last seen earlier |

No dot means they show no status to you, or their last seen is too old to
show. Choose what others see in **Settings → Security & Privacy → Online
status**.

- **Who sees my dot**: **Everyone** (anyone who sees your name), **People I
  share with** (recommended: classmates, teachers and family) or **Nobody** (no
  dot, anywhere). Co-instructors and people you chat with see your dot only
  through a classroom you share or a guardian link, or when you choose
  **Everyone**.
- **How my last seen shows**: **Roughly** (recommended: "Seen 15 min ago",
  "Seen today", "Seen this week"), **Just "recently"** ("Seen recently", for
  up to a day) or **Exact time** ("Seen at 14:32", then "Seen 12 Dec", for up
  to 30 days). Others never see more than you pick.
- **Hide my last seen** hides only your last seen: your green dot still shows
  while you are here. It works both ways. You stop seeing when others were
  last here, but still see who is on now.
- **Show other people's dots in** picks the places that show dots. On by
  default: **Classroom members**, **Classroom chat**, **Live tutoring**,
  **Teaching team** and **Guardian links**. Off by default: **Discussion
  authors**, **Course bylines** and **Search results**. **Reset** restores the
  defaults.

The learner tour has a stop, **Your online dot**, with the same choices.

### For guardians

A supervised learner's online status follows their guardians' choices, not
their own. Open the child's page and its **Privacy** tab:

- **Who sees their dot**: **Classmates, teachers and you**, **Only you**
  (recommended, and what holds until you choose) or **Nobody**. **Everyone** is
  not offered for children.
- **How their last seen shows**: **Hidden** (recommended, so the last seen is
  hidden by default), **Roughly**, **Just "recently"** or **Exact time**. The
  green dot still shows while they are here.

The child page header shows the child's dot and a line such as "Status:
Only you · Hidden last seen"; **Change** opens the Privacy tab. With more than
one guardian, the narrowest choice of each guardian holds.

The guardian tour has a stop, **Your children's online dot**. With several
children, **Same for all children** sets one choice for all of them; turn it
off to choose per child. You can change these any time on each child's Privacy
tab.

The child sees these choices in **Settings**, marked **Set by** their guardian,
but cannot change them. Their page says who can see them and suggests asking
the guardian for a change.

## Where your data is stored

| OS | App data directory |
|---|---|
| macOS | `~/Library/Application Support/org.alexandria.node/` |
| Linux | `~/.local/share/org.alexandria.node/` (or `$XDG_DATA_HOME/org.alexandria.node/`) |
| Windows | `%APPDATA%\org.alexandria.node\` |

`alexandria path` prints the active profile's directory on any platform, and
`alexandria --json path` adds the app data root (see the
[CLI](../cli/README.md#diagnostics-and-cleanup)).

Inside it, every profile owns its own tree:

| File or directory | Holds |
|---|---|
| `profiles_index.json` | The public list the picker reads before any vault is unlocked: network id, display names, avatars, colours, timestamps. **No keys, DIDs or stake addresses.** An index from an older format or a different network is refused |
| `profiles/<uuid>/vault/` | The profile's encrypted vault (Stronghold on desktop, AES-256-GCM + Argon2id on mobile) |
| `profiles/<uuid>/alexandria.db` | The profile's SQLCipher database, keyed from its password |
| `profiles/<uuid>/iroh/` | Content-addressed blob store (course content, profiles) and node secret |
| `profiles/<uuid>/plugins/` | Installed plugin bundles |
| `profiles/<uuid>/videocache/` | Materialised video files for playback, cleared when the profile locks |
| `profiles/<uuid>/packages/` | SCORM and cmi5 package files you opened from disk, kept on this device and never shared unless you publish the course |
| `profiles/<uuid>/packagecache/` | Unpacked package files, rebuilt from the package whenever they are needed |

**Packages.** **Open a package file** on the courses page plays a SCORM or cmi5
package from disk in a draft course that stays on this device. A package in a
published course is stored with the course's other content in `iroh/`.

**Activity log.** Your learning records (what you started, finished, passed and
scored) are kept in the profile's database. Open them from the avatar menu →
**Activity log**: you can export them as a signed file of standard xAPI
statements, delete some or all of them, and see any record a recipient refused.

### Search history

Open the search palette with the field empty. **Recent searches** repeats a search
you previously opened a result from. **Jump back in** opens the item itself.
Select **×** beside an entry to remove it, or highlight it and press
**Shift+Delete** or **Shift+Backspace**. Removing one entry is immediate.

**Clear all** clears both groups. Choose **Undo** within six seconds, while the
palette is still open, to restore them. Your encrypted profile database keeps
up to 20 searches and eight opened items on this device. Entries expire after
90 days without use. During an assessment or interview check, the palette hides
saved entries and pauses recording. Your earlier history is available again
when the check ends. To clear it or turn remembering off, open
[Settings → Security & Privacy → Privacy](settings.md#search-history).

## Starting over

Delete one profile from the picker. To wipe **every** profile on the device:

```bash
alexandria db reset --force
```

or delete the app data directory above by hand.

### Older installs

- **Single-vault layout.** The pre-profile layout is not supported and is
  never migrated. The app leaves legacy top-level `alexandria.db`,
  `stronghold/` or `vault/`, `iroh/`, `plugins/` and `videocache/` entries
  untouched, reports them, and starts onboarding for a fresh profile. Move
  them aside once you have exported anything you need.
- **Unencrypted database.** The app refuses to open an unencrypted legacy
  `alexandria.db` and shows an error rather than touching it. Move that file
  aside (or delete it) and run onboarding again.

## Course covers

In the composer, **Add cover** (or **Change cover**) draws a cover in the style
of the example courses. **Shuffle** for another design, or pick a **Picture**
and a **Colour**; **Use this cover** keeps it. A course with an uploaded image
keeps the image, which is shown instead of a drawn cover. A drawn cover stays
on the device that made it; peers do not receive it yet.

## Authoring in Studio

When you keep a three-step hint ladder for a question in a quiz you wrote, the
published course includes that practice question, its self-check answer and the
hints you approved. Learners can reveal the hints one at a time offline. The
other questions in the quiz and your author-only notes stay in the draft.
