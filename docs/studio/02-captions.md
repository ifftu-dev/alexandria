# 02 Captions in the player

Triage: ready-for-agent
Part of: ../studio-spec.md

The player's caption button works, for Studio videos and for any video with a caption file.

- [x] A video element holds caption tracks by language, as content hashes of WebVTT files, in the draft and the signed course document.
- [x] The instructor can add a `.vtt` or `.srt` file by hand.
- [x] The button is hidden when there are no captions, and the learner's choice is remembered.
- [ ] Captions show above the controls, in fullscreen and on phones, and follow the learner's text size.
- [x] A transcript opens beside the video, and choosing a line jumps to it.
