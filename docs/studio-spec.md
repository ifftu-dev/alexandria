# Studio: videos, tutorials and assessments

Status: active
Updated: 2027-01-02
Triage: ready-for-agent
Repos: alexandria

An instructor writes a lesson or the notes for a tutorial. Studio turns it into a narrated video, and into assessments that use whichever plugin fits. AI drafts, the instructor edits and decides, and everything AI did is credited where learners see it and where software can read it. Background: [plugins.md](plugins.md), [plugin-downloads-spec.md](plugin-downloads-spec.md), [app-size-and-background-spec.md](app-size-and-background-spec.md), [ADR 0004](adr/).

## Problem Statement

- **Making a lesson video needs another product.** The composer accepts a finished file and nothing else. Learners cannot turn on captions: the button says they are coming.
- **AI can draft a quiz and stops there.** It knows nothing about plugins, so a programming lesson gets a multiple-choice quiz when it should get code to write.
- **Nobody checks a drafted assessment but the instructor.** A wrong answer key or an unsolvable exercise reaches learners unless the instructor happens to spot it.
- **AI's part is invisible.** Kept drafts become ordinary course content. A learner cannot tell, and a file that leaves Alexandria carries no trace.

## Solution

From a saved lesson, or from a tutorial, an instructor opens Studio and picks **Video** or **Assessment**.

- **Video.** AI turns the lesson into scenes: words to say and a picture for each. The instructor edits the words and the values in each picture. Alexandria draws, voices, captions and saves the video on the instructor's computer.
- **Assessment.** AI reads the lesson and what each available plugin is good for, then proposes a few activities with a reason for each. The instructor picks. AI fills in the plugin's own content, and the plugin's real grader marks a right and a wrong answer before the instructor sees the draft.
- **Credit.** Alexandria compares the finished work with what AI wrote and states the result. The instructor does not type it and cannot remove it.

## Decisions

Settled with the owner on 2027-01-02 unless marked *proposed*.

1. Studio is native to the Teach workspace. It is not an extension.
2. Videos, tutorials and assessments come first. Drafting a whole course from a brief comes later and reuses both.
3. Lessons do not embed videos from other sites.
4. AI use is credited in everything Studio makes. The credit is easy to see and can be detected by software. It is fair to both the instructor and the learner.
5. Studio knows plugins: it chooses among them and fills them in, and a plugin describes itself to Studio.
6. *Proposed.* Pictures come from fixed layouts that Alexandria draws. AI picks a layout and supplies words and numbers, never code, markup or addresses.
7. *Proposed.* A voice is the instructor's own recording or a local AI voice. Recording needs no download and works in every language.
8. *Proposed.* Phones plan, edit, record and review. Computers save the video.
9. *Proposed.* A draft whose own right answer fails its plugin's grader is never offered for keeping.

## Video

**A plan holds values.** `VideoPlan` has up to 20 scenes. Each has narration and one picture from nine layouts: title, story, steps, compare, bars, formula, schedule, decision, question. Story scenes have people who stand in a shop, an office or a plain setting, and who speak in bubbles. Colours follow the course cover.

**Sentences are the clock.** Each sentence is voiced on its own, so its length is known exactly. Sentence starts time the captions, bring items on screen and set the chapters. Nothing is guessed from word counts.

**The preview is the video.** One function draws a moment of the video onto a canvas. The preview calls it while playing and the export calls it thirty times a second, so they cannot differ.

**The webview's encoder saves it.** WebCodecs writes H.264 and AAC, and Mediabunny (MPL-2.0) writes the MP4. Measured on an Apple M4 Pro in WKWebView at 1080p, two exports at once: an 85-second video took 22 s and 10.4 MB, a 113-second video took 26 s and 11.8 MB. There is nothing to download.

**The voice runs in Rust.** Kokoro (82M, Apache-2.0) through `crates/alexandria-voice`, the Kokoro part of `any-tts` (MIT or Apache-2.0, candle, no native libraries). On the same machine it speaks about twice as fast as real time on the CPU. Its weights are 327 MB as published, so a smaller format is part of ticket 05. It is a model pack like speech and search: offered with its size, asked for again on metered connections, removable in Settings. It speaks English, Hindi, Spanish, French and Chinese. Bengali, Marathi, Telugu and Urdu lessons use recording until a voice good enough for them exists.

**Captions from speech.** Videos voiced by Studio already know their words and times. For anything else, Studio can write down what is said, in all nine languages, with a model the instructor picks (ticket 10). Word error rates on 20 [FLEURS](https://huggingface.co/datasets/google/fleurs) test clips for each language, on an Apple M4 Pro (characters instead of words for Chinese):

| | en | es | fr | zh | hi | ur | bn | mr | te |
|---|---|---|---|---|---|---|---|---|---|
| Whisper large-v3-turbo, 5-bit, 574 MB, MIT | 5% | 2% | 7% | 7% | 29% | 23% | 83% | 76% | 82% |
| Omnilingual ASR CTC 1B, 8-bit, 1 GB, Apache-2.0 | | | | | 20% | 59% | 25% | 35% | 32% |
| Omnilingual ASR CTC 300M, 8-bit, 328 MB, Apache-2.0 | | | | | 35% | 74% | 35% | 43% | 36% |

So Whisper turbo is the default for English, Spanish, French, Chinese and Urdu, and Omnilingual 1B for Hindi, Bengali, Marathi and Telugu. Twenty clips show which model is better, not an exact rate. Captions in the second group always need editing, and the editor says so. IndicConformer (MIT) may do better, but its files need a Hugging Face account.

**Chosen over.** Remotion needs a paid licence for larger companies. Motion Canvas and Revideo are MIT but run scene code, which AI would have to write. Manim needs Python. Piper voices cover more languages but each has its own data licence. Operating-system voices restrict publishing what they say. FFmpeg would add a download and patent questions that the system encoder avoids.

**AI drafts a plan, never a picture.** The model returns scenes as values for the nine layouts. A reply whose picture does not fit is sent back once with the reason. If it still does not fit, the scene keeps its words and shows its title instead. For a number the lesson does not contain, the model must give the sum that makes it, and the app works the sum out from the lesson's own numbers. Any other number is listed on its scene until the instructor corrects or confirms it. A new draft keeps locked scenes in their places. The credit compares each scene with every draft made for the lesson, so a scene the instructor rewrites stops being credited to AI.

**Saving is a job you can leave.** Each sentence's sound is stored under a hash of its text, voice and model version, so changing one scene voices only that scene. Closing the app keeps the plan and finished sound. Nothing resumes by itself.

## Tutorials

A tutorial is a short piece built around one video, stored as a course with a single chapter. Studio treats it the same way, with three differences:

- **It can start from notes.** A tutorial often has no written lesson yet. The instructor types or pastes notes, or a list of steps. Studio keeps them as the tutorial's written version beside the video, so learners can read as well as watch, and drafts are made from that text.
- **The video is the centre.** Studio suggests a length of two to five minutes, and proposes a *steps* or *story* opening that says what the learner will be able to do. Chapters come from the scenes.
- **It ends with a check.** After the video is kept, Studio offers one short assessment from the same text. A tutorial about writing a loop gets a coding exercise, and one about reading a chart gets match-the-graph or a quiz. Skipping it is fine.

A tutorial copied into a course keeps its plan, captions and credit, so its scenes can still be edited there. Recording the screen for software tutorials is ticket 09.

## Assessment

**Plugins describe themselves.** A plugin bundle may hold `studio.json`, a guide with one or more activities:

| Field | Meaning |
|---|---|
| `id`, `name`, `evidence` | The activity, and what completing it shows |
| `use_when`, `avoid_when` | Short text that helps a model choose |
| `mentions` | Optional words, such as a programming language's name. The activity is suggested only for a lesson that uses one |
| `content_schema` | Strict JSON Schema for the lesson content the plugin reads |
| `answer_schema` | Strict JSON Schema for a submission |
| `rules` | What a good one needs, in plain sentences |
| `example` | Content, a right answer and a wrong answer |
| `checked_by` | `grader`, `instructor` or `practice` |

The guide is data. It reaches a model as labelled reference text, and the model's reply is accepted only as JSON that fits the schema. Built-in guides are compiled in. A community bundle's guide is covered by its signed `files` map like every other file. The manifest does not change, so plugin identities do not either.

**Two steps, both visible.** *Plan* sends the lesson and the guides' descriptions, and returns two to five suggestions, each with what it tests and why this plugin. *Write* sends the lesson and one guide for each suggestion the instructor picked. The instructor sees where each request goes before it is sent, as with every draft.

**The grader checks the draft.** AI must supply a right answer and a wrong one. Studio runs the plugin's own grader in its sandbox:

- the right answer scores full marks;
- the wrong answer and an empty one score below the pass mark;
- starter code does not already pass.

If any check fails, AI gets one try with the reason: which field is wrong, or which test failed and what the answer printed. A second failure is shown as failed, with nothing to keep. Activities an instructor marks say so, and their rubric is checked for shape only.

**Reaching learners.** A published course leaves out answer keys, so today a coding exercise made without a visual editor does not reach learners at all. Studio's activities are published the way its reviewed quizzes are: as practice, with the answers a self-check needs. Practice gives feedback and completion, and never a credential. An activity that should count towards one goes through the existing assessment bank.

**First activities.** Quiz, essay with rubric, coding exercises in JavaScript, TypeScript, Python and C++, match-the-graph, dictation and reading from Language Lab, and reviewed work from IRL Review. Plugins with their own visual editor and no schema (3D Model Explorer, Workout Assist) are suggested by name, and the instructor fills them in.

**Answers stay private.** Right answers and hidden tests go into `grader_private`, as they do today, and the sample answers stay in the draft on the instructor's device.

## Credit

**Worked out, not typed.** Studio keeps what AI wrote. When something is kept, Alexandria compares it with the result, for words and pictures separately:

| Result | Shown as |
|---|---|
| Unchanged | Written by AI |
| Some of the AI's phrases remain | Written by AI, edited by the instructor |
| Almost none remain | No AI credit: it is the instructor's work |

"Almost none" is less than a fifth of the three-word phrases that were the AI's own. Phrases the instructor had already written never count as the AI's.

An AI voice is always named as one. Drawing is credited to Alexandria. Studio never shows a percentage, because it would claim a precision the comparison does not have. Later edits in the composer are compared again when the course is published, so the credit matches what learners get.

**Seen.**

- A small label on the lesson, before it starts: "Made with AI help". It opens **How this was made**: who did the words, pictures and voice, which models, and that the instructor reviewed it.
- On a video, the same notice for the first five seconds, and a last screen with the full credit. Both are part of the picture, so they survive copying and re-encoding.
- The instructor sees the exact credit before keeping a draft.
- Nothing is shown when AI did nothing.

**Detected.**

- The course document carries `made_with` for each lesson. The author signs the document, so the credit cannot be changed without breaking the signature.
- Each video file carries signed [Content Credentials](https://c2pa.org/) (C2PA) with the standard IPTC source types for AI media. The signature breaks if the file changes. Measured: 13 KB and under 10 ms.
- The file's ordinary title and comment fields say the same, for software that reads only those.
- Coding and quiz content is text inside the signed document, so `made_with` covers it.

**Limits, stated plainly.** Content Credentials can be stripped from a copied file; the on-screen credit then remains. General C2PA tools show the signer as unrecognised, because Alexandria authors are not on a commercial trust list. Text pasted in from another AI product is not detected, and Studio does not guess. An inaudible watermark in the voice is a later ticket.

## Questions every feature answers

- **Owner.** The Teach workspace.
- **Invited people.** Learners and co-instructors without Teach can watch, read captions, take assessments and see credits.
- **Downloads and background work.** Nothing until an AI voice or a plugin is chosen. Nothing runs when Studio is closed.
- **Offline.** Planning by hand, editing, recording, local voices, saving and grader checks all work. Drafting needs the instructor's model, which may be local.
- **Removing Teach.** Plans, drafts and sounds stay in the profile and return with the workspace. The composer's existing warning covers unreviewed drafts.
- **App stores.** The voice pack is model data, run by code in the app. Graders follow [plugin-downloads-spec.md](plugin-downloads-spec.md), decision 3. AI voices and drafts are labelled as the stores ask.

## Tests

Two courses and a tutorial are the test:

- **A short tutorial**, "Read a forecast in three minutes", started from notes and ended with a quiz.
- **Customer data for business students.** A character story with before-and-after charts ("Cause or coincidence?"), then a quiz and a reviewed recommendation.
- **PMP refresher.** Earned value, a schedule and a decision ("Is the forecast credible?"), then a quiz and a reviewed sponsor briefing.

A Python lesson joins them for graded plugins. Both video plans are fixtures in `src/media-studio/fixtures/`, and their numbers match the courses.

## Tickets

- [01 Scene engine and export](studio/01-scene-engine.md)
- [02 Captions in the player](studio/02-captions.md)
- [03 Credit: compare, sign, show](studio/03-credit.md)
- [04 Plugin guides and checked drafts](studio/04-plugin-guides.md)
- [05 Voices and recording](studio/05-voices.md)
- [06 Studio screens](studio/06-screens.md)
- [07 AI scene plans](studio/07-scene-plans.md)
- [08 Encoders on every computer](studio/08-encoders.md)
- [09 Tutorials](studio/09-tutorials.md)
- [10 Captions from speech](studio/10-transcription.md)

01 to 04 do not depend on each other. 10 needs 02. 06 needs 01, 03 and 05. 07 needs 03 and 06. 09 needs 04 and 07.

## Out of scope

- Drafting a whole course from a brief.
- AI-generated photographs or film, and copying a real person's voice.
- Running code that AI wrote to make a picture.
- Servers. Everything runs on the instructor's device or with the model they connected.
