# Courses without internet

Status: draft
Updated: 2027-01-02
Triage: needs-triage
Repos: alexandria

A person can keep a whole course on their device, save it to a file, carry that file on a USB stick or send it to another device, and open it there without internet. It builds on [workspaces-spec.md](workspaces-spec.md), [app-size-and-background-spec.md](app-size-and-background-spec.md), [plugin-downloads-spec.md](plugin-downloads-spec.md), [course-access-spec.md](course-access-spec.md) and [copying-checks-spec.md](copying-checks-spec.md).

`needs-triage` until the owner has answered the questions at the end and approved mocks.

## Problem Statement

- **Learning stops with the connection.** A lesson's video is fetched when the lesson opens. Enrolling brings the lesson list, standards packages and review terms, not the whole course.
- **A class downloads the same course 40 times.** A school with one slow line, or none, cannot use Alexandria.
- **There is no way to hand someone a course.** A link needs internet at both ends.

## Solution

**Keep on this device.** A course page has one action that downloads everything the course needs, shows its size first, and says when the course is ready for offline use.

**Save as a file.** From the same place, a person saves one or more courses as a **course file** (`.alexcourse`). The teacher brings it on a USB stick, or sends it with whatever the device already has for sharing files.

**Open a course file.** Opening it shows the title, author, licence and size of each course inside. The app checks every file against the author's signature, and the course appears in Learn like any other.

A course file holds published courses and nothing about the person who saved it.

## User Stories

1. As a learner with internet only in town, I want to download a whole course there, so that I can finish it at home.
2. As a teacher, I want to put a course on a USB stick once, so that 40 students can open it without 40 downloads.
3. As a teacher, I want to know the size before I start, and to leave out the videos when the stick or the phones are small.
4. As a student, I want the lessons, videos, quizzes and activities to work from the file, and to be told which ones cannot.
5. As a student, I want my progress kept on my device, and work that needs my teacher sent when I am next online.
6. As an author, I want my name, licence, credits and AI credits to stay with the course wherever the file goes, so that nobody passes off a changed copy as mine.
7. As a student, I want a changed or damaged file refused with a plain reason.
8. As someone who passes a file on, I want it to contain no trace of me or my learning.
9. As a guardian, I want a child's device to treat a course file with the same care as an invitation.

## Decisions

Settled with the owner on 2026-12-31: one file can hold several chosen courses, with their activities and media, for carrying on a USB stick or sending over a local network. It comes after workspaces and does not hold up a launch. The rest is proposed here.

**What goes in**

1. Only a published public course can be saved, as one exact version. The file carries the signed course document unchanged and the files it names by hash.
2. **The signed document is the packing list.** Lessons, videos, attachments, standards packages, public activity settings, cover and text fingerprint go in because the document names them. Two things need work first: lesson text can link to an image on the web, and the document has no place for captions or transcripts. Ticket 2 makes publishing store linked images with the course, and adds the missing fields.
3. The screens of the activities a course uses go in too. Graders are already in the app.
4. Files are copied byte for byte. Nothing is compressed again or converted, so signatures hold and marks embedded in a video or image stay in it.
5. A person can leave out videos. The lesson then says the video needs a connection and the rest works, as it does today.
6. Language and speech models are not included. The file says which lessons need one.
7. Never included: progress, answers, notes, credentials, discussions, drafts, and the name or device of whoever saved it. Saving the same versions with the same choices produces the same bytes.

**Who may save and share**

8. Anyone can save any public course that states a licence. Every licence offered, all rights reserved included, lets Alexandria devices pass copies on, and the author is told so when publishing. A course with no stated licence can be saved only by its author.
9. Private courses cannot be saved to a file. Their content is readable by members only.

**Opening**

10. Nothing in a course file is trusted for being there. The document must carry a valid signature, and every file must match a hash in it. What does not match is refused and named.
11. A course appears only once its document and lessons are in place. Opening the same file twice changes nothing. An interrupted import continues where it stopped.
12. A newer version already on the device is kept. An older one is updated, with progress handled as for any course update. A course whose id belongs to a different author is refused.
13. An imported course is not announced or served to other devices until this device has seen the same version in the public catalogue. Until then the course page says **Opened from a file**.
14. Notices the device knows about, such as a copying ruling, show on an imported course. Notices it has not heard of appear when it is next online.
15. Importing enrols nobody. The course waits in Learn until the person starts it.
16. A course opened from a file stays until the person removes it. It is not cleared to make room.

**What works offline**

17. What a learner's device can run today after downloading it also runs from a file: lessons, videos, practice quizzes, activities and standards packages. Progress is saved. Ticket 2 lists each lesson type and what it needs, and the course page names any that will not work. Teacher reviews, endorsements and discussions wait for a connection. An assessment held by an organisation's hosted service needs one.

## How it fits the other work

**Modularity**

| Question | Answer |
|---|---|
| Workspace | Core. Keeping, saving and opening a course are in Learn, on the course page. Teach shows **Save as a file** on a published course as a shortcut to the same screen |
| Without a workspace | Everything. Opening a file adds no workspace, and a teacher handing out someone else's course does not need Teach |
| Downloads and background | Only what the person asks for. No background job while idle |
| Offline | Saving a kept course and opening a file need no connection |
| Removing a workspace | Nothing changes. Kept courses belong to the person, not to Teach |
| Stores | The file holds lessons and media, never native code. Activity screens run in the same sandbox as downloaded ones and only when their hash is already listed in the installed app. Community plugins follow their usual install path |

Research papers already promise "Save a copy" as a file. The format leaves room for them, and that work decides whether to use it.

**Media Studio**

Media Studio makes lessons and videos inside Teach. A course file starts where the studio ends, at the published version, which puts four requirements on it:

- **Everything a learner needs is published by hash**: the final video, its captions, its transcript and its still image. No lesson plays from a web host. The fields ticket 2 adds to the signed document serve both pieces of work, so they are agreed once.
- **AI credit travels.** The credit learners see is part of the signed course document, so it shows offline. A machine-readable mark inside a media file survives because files are copied unchanged. Both are tested here with a real generated lesson.
- **Working files stay home.** Briefs, scripts, scenes, voices and rejected takes never enter a course file.
- **Size is visible while making.** The studio shows what each video adds to the whole course, because that is what a school has to carry.

## Implementation notes

- **One list, four uses.** One function takes a signed document and returns every file it needs: hash, size, kind, and the lesson it belongs to. Keeping a course, saving it, checking a file and showing sizes all use it. `commands/courses.rs` builds most of this list when publishing (`public_lesson_hashes`); `packages::course_packages` and `commands/enrollment.rs` hold the rest. Move them into it instead of adding a fourth version.
- **Keeping a course.** Fetch through `ContentResolver` with the stated sizes, a few files at a time, resumable, with the metered-connection question that plugin downloads ask. Record it per profile. Eviction in `content_store/storage.rs` already ranks what to clear first; kept courses join the tier that is never cleared.
- **The file.** A ZIP without compression: `course-file.json`, then `files/<BLAKE3>`. The JSON holds the format version, the document hash of each course and a list of anything left out. It is a table of contents only and is never believed over the signed documents.
- **Writing.** Stream to a temporary name and rename at the end. Entries are sorted, with fixed dates, so the output is the same each time. Check the free space first.
- **Reading.** Treat it as hostile input: limits on entry count, document size and total size before reading, no paths taken from the archive, and each file hashed while it streams into the store. `crates/alexandria-studio/src/package` already reads untrusted archives this way; reuse its checks.
- **Into the database.** `hydrate_catalog_course_db` already writes a verified document into the course tables in one transaction. Use it, and record the origin as a file. Serving checks that origin for decision 13.
- **Activity screens.** They go through `plugins/files.rs` into the device store, which accepts only hashes in the installed app's index. An app of another version may need other screens; the lesson then asks for a connection. Recommend the same app version across a classroom.
- **Large files.** Sticks formatted as FAT32 cannot hold a file of 4 GB or more. When a choice of courses goes over that, save several files split between courses. When one course alone goes over, say so and suggest leaving out videos or an exFAT stick.
- **Phones.** Open and save through the system file picker on all five platforms. Opening by tapping the file needs the type registered with each system; ticket 5 confirms what Tauri supports on iOS and Android.
- **Local network.** The app dropped mDNS, so devices do not find each other without internet. Systems already send files nearby, and that is enough for the first release. Ticket 6 tries a direct transfer: the teacher's device shows a QR code and students' devices fetch from it over the school's Wi-Fi.

### Formats considered

| Option | Result |
|---|---|
| ZIP, uncompressed | Chosen. Opens with ordinary tools, can be read from the middle, and the app already uses the `zip` crate |
| SCORM or cmi5 package | Rejected. Made for other systems: loses the signature, the author's identity and Alexandria's activities |
| A folder on the stick, as Kolibri does | Rejected as the format. Phones handle one file better than a folder. Kolibri is the closest existing tool and shows that schools do work this way |
| A new binary format | Rejected. Nobody else could open or check it |

## Testing

- Rust: save then open on a second profile with no network gives the same course; one changed byte, a missing file, an extra file, a wrong signature, another author's id, an oversized entry and a truncated file are each refused; the same choice gives the same bytes; the output holds none of the saver's identifiers.
- Rust: an imported course is not served, and is once the catalogue names the same version.
- Vitest and Playwright, phone 360 and desktop 1280 in both themes: sizes, leaving out videos, progress, a file with several courses, a refused file.
- By hand, with every radio off: save on a Mac, open on Windows, Android and iPhone from a USB stick, and finish a course that has a generated video, a quiz, an activity and a standards package. Time 1 GB on a low-end phone.

## Build order

| # | Ticket | Needs |
|---|---|---|
| 1 | Mocks: keeping a course, choosing what to save, opening a file, a refused file, sizes, the note on an imported course. Owner sign-off | — |
| 2 | The list of files a course needs, linked images stored when publishing, fields for captions and transcripts, and **Keep on this device** | 1, and agreement with Media Studio on the fields |
| 3 | Save as a file | 2 |
| 4 | Open a course file, and the serving rule | 2, 3 |
| 5 | Open from the system's file manager and share sheet on all five platforms | 4 |
| 6 | Trial: direct transfer over local Wi-Fi with a QR code, 10 devices, no internet. The owner decides from the results | 4 |

Ticket 2 is useful alone and can ship first. The check with a generated lesson waits for Media Studio's first published video.

## Questions for the owner

1. **Under-18s.** Should a child's linked profile ask the guardian before opening a course file? Proposed: yes when the device has not seen the course in the public catalogue, as for an invitation to a private course, with a way for the guardian to approve on the child's device. Without that, a child with no connection could never open one.
2. **Leaving out videos.** Offer it, as in decision 5? Proposed: yes, off by default.
3. **Courses with no licence.** Only their author can save them, as in decision 8?
4. **Local Wi-Fi transfer.** Try it after files work, as in ticket 6, or leave it out?

## Out of scope

- Exporting to Moodle or other systems.
- Saving drafts, private courses, progress or credentials. Moving work between a person's own devices is what pairing does.
- School-managed devices, and collecting a class's work without internet.
- Carrying the app's installer in the course file.
