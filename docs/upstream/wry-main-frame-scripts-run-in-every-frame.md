# Draft issue: wry

Status: draft
Updated: 2026-12-31

Not yet filed upstream.

**Repo:** https://github.com/tauri-apps/wry
**Affects:** 0.55.1 to 0.58.3 (Windows and Android)
**Our workaround:** `patches/wry`, via `[patch.crates-io]`

---

**Title:** Main-frame initialization scripts also run in subframes on Windows and Android

**Body:**

`with_initialization_script_for_main_only(script, true)` runs the script in the
main frame only on macOS, iOS and Linux. WebView2 and Android's
`addDocumentStartJavaScript` have no main-frame option, so there the script runs
in every frame.

### Our change

- On both platforms a main-frame script is wrapped in a check of `window.top`
  before it runs. The Windows `ipc` object is set up under the same check.
- An Android WebView without document-start scripts has them written into the
  HTML by the custom protocol handler. We do this for the app's own pages only,
  not for every custom scheme.

### When to drop the patch

When upstream keeps main-frame scripts to the main frame on all platforms.
Until then, copy the crate from the registry again on every bump and reapply
the change; `npm run check:tauri-commands` fails when the lockfile stops using
the patched copy.
