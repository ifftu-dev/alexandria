# 10 Captions from speech, in every language

Triage: ready-for-agent
Part of: ../studio-spec.md

Write down what is said in any video or recording an instructor owns: uploaded videos, a voice recorded in Studio, and older lessons. Videos voiced by Studio do not need this, because their words and timing are already known.

- [ ] The instructor chooses a model for each language. The choice shows its size, where it runs and how well it did in our measurements.
- [ ] Defaults are open models that run on the instructor's computer, as listed in the spec. Nothing downloads before the instructor agrees.
- [ ] A connected provider that offers OpenAI-compatible transcription can be chosen instead. Studio says that the sound leaves the device, and where it goes, before sending it.
- [ ] All nine app languages work. A language with a weaker model says so before transcribing.
- [ ] Words come back with times, become captions through the same WebVTT path as ticket 02, and can be edited beside the video.
- [ ] Nothing reaches learners until the instructor has kept the captions. Kept captions are credited (*Captions*, with the model).
- [ ] Long recordings show progress, can be stopped, and continue from the last finished part.
- [ ] A test transcribes one short clip for each language and compares error rates with the recorded ones.
