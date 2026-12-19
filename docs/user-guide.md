# User guide: profiles, onboarding and your data

Status: live
Updated: 2026-12-19

How to set up Alexandria for the first time, share a device between several
people, and find or remove your data. How profiles are isolated internally is
in [multi-user profiles](multi-user-profiles.md).

> Alexandria is alpha software. Do not use it with real credentials, real
> funds or sensitive data.

## First-time onboarding

1. Launch the app. You see the onboarding screen.
2. Everyone is a **learner**. Add **Instructor** and/or **Parent/Guardian** if
   they apply; you can change this later in Settings.
3. Give a **birthdate**. It stays on the device and is never published. If you
   are under 18 you will be asked to invite a guardian at the end.
4. Pick a profile name / username. It is shown on the profile picker and can
   be renamed.
5. Create a password. It encrypts this profile's vault.
6. A 24-word BIP-39 recovery phrase is generated (CIP-1852 derivation), and
   payment and stake addresses are derived (preprod testnet).
7. **Back up the recovery phrase.** It is the identity and wallet for this
   profile.
8. Learners then set a **goal** (an exam, a curriculum, a job role or a job
   description) that resolves to a target skill graph, and can upload a
   **resume or transcript** to bootstrap the skills they already have.
9. The P2P node starts and connects to the network.

What happens next depends on your roles:

| Role | Where you land |
|---|---|
| Minor (under 18) | A holding screen with a single-use, seven-day invite code. A parent installs Alexandria on **their own device**, creates a Parent profile and enters the code. You see their name and confirm; your profile unlocks once their device finishes the link (keep both devices online). **Check activation** always says what it found (no request yet, a request to confirm, or confirmed and waiting for their device) with the time it checked, or that the check could not be completed |
| Instructor | Instructor mode, with the course composer and dashboards. Toggle learner/instructor mode with `Cmd/Ctrl + Shift + M` |
| Parent/Guardian | The guardian dashboard, showing each linked child's activity |

Later launches open the **profile picker**: an avatar grid of every profile on
the device. Pick one and enter its password.

## Switching users

- **Avatar menu** (top right) → **Switch user** locks the current profile and
  returns to the picker.
- **Keyboard:** `Cmd/Ctrl + Shift + U` from anywhere.
- **Add another profile** from the picker's **Add user** tile. It runs
  onboarding again with a new name and password.

Each profile is fully isolated: its own vault, encrypted database, content
cache, plugins and network identity. Switching shuts the current profile's
services down and starts the next one's; any live tutoring session ends.

To use the same identity on another device, restore the recovery phrase into a
new profile on that device. It appears to the network as a separate peer.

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

On a phone, the switch beside **Courses** shows the cards side by side or
stacked. The progress bar colour and where chat opens on a phone are under
**Settings → Appearance & Accessibility** (see [settings](settings.md#home-and-phone-navigation-keys)).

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
