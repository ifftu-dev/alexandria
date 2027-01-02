# 01 Scene engine and export

Triage: ready-for-agent
Part of: ../studio-spec.md

Plan model, sentence timing, ten layouts, credit screens and MP4 export in `src/media-studio/`.

- [ ] `readPlan` refuses unknown layouts, oversized text and repeated scene ids, and drops unknown fields.
- [ ] One drawing function serves preview and export.
- [ ] Text fits its box at the longest allowed length, in Latin, Devanagari, Chinese and right-to-left scripts.
- [ ] Cancelling an export leaves no partial file.
- [ ] Both fixture videos export in WKWebView with sound, title and credit.
