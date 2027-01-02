import assert from "node:assert/strict"
import test from "node:test"

import { classifyChangedFiles } from "./classify-ci-changes.mjs"

test("checkout attributes run backend, mobile, wasm, security and release gates", () => {
  assert.deepEqual(classifyChangedFiles([".gitattributes"]), {
    backend: true,
    frontend: false,
    mobile: true,
    android_grader: true,
    verify_wasm: true,
    scorm2004: false,
    security: true,
    release: true,
  })
})

test("verifier-only changes run backend, mobile, wasm and security gates", () => {
  assert.deepEqual(classifyChangedFiles(["crates/alexandria-verify/src/lib.rs"]), {
    backend: true,
    frontend: false,
    mobile: true,
    android_grader: true,
    verify_wasm: true,
    scorm2004: false,
    security: true,
    release: false,
  })
})

test("media-only changes run backend and mobile gates without wasm verifier", () => {
  assert.deepEqual(classifyChangedFiles(["crates/moq-media/src/lib.rs"]), {
    backend: true,
    frontend: false,
    mobile: true,
    android_grader: true,
    verify_wasm: false,
    scorm2004: false,
    security: true,
    release: false,
  })
})

test("command-only changes run backend and mobile gates without wasm verifier", () => {
  assert.deepEqual(classifyChangedFiles(["src-tauri/src/commands/courses.rs"]), {
    backend: true,
    frontend: false,
    mobile: true,
    android_grader: true,
    verify_wasm: false,
    scorm2004: false,
    security: true,
    release: false,
  })
})

test("CLI and MCP changes run backend gates without mobile, emulator or wasm verifier", () => {
  for (const path of ["cli/src/tui/app.rs", "crates/alexandria-mcp/src/lib.rs"]) {
    assert.deepEqual(classifyChangedFiles([path]), {
      backend: true,
      frontend: false,
      mobile: false,
      android_grader: false,
      verify_wasm: false,
      scorm2004: false,
      security: true,
      release: false,
    }, path)
  }
})

test("verify-wasm-only changes skip mobile and android emulator", () => {
  assert.deepEqual(classifyChangedFiles(["crates/alexandria-verify-wasm/src/lib.rs"]), {
    backend: true,
    frontend: false,
    mobile: false,
    android_grader: false,
    verify_wasm: true,
    scorm2004: false,
    security: true,
    release: false,
  })
})

test("frontend-only non-SCORM changes do not request Rust or SCORM 2004 replay", () => {
  assert.deepEqual(classifyChangedFiles(["src/pages/Home.vue"]), {
    backend: false,
    frontend: true,
    mobile: false,
    android_grader: false,
    verify_wasm: false,
    scorm2004: false,
    security: false,
    release: false,
  })
})

test("desktop UI fixtures and browser configuration run frontend gates", () => {
  assert.deepEqual(classifyChangedFiles(["tests/desktop-ui/controls.spec.ts"]), {
    backend: false,
    frontend: true,
    mobile: false,
    android_grader: false,
    verify_wasm: false,
    scorm2004: false,
    security: false,
    release: false,
  })
  assert.deepEqual(classifyChangedFiles(["playwright.config.ts"]), {
    backend: false,
    frontend: true,
    mobile: false,
    android_grader: false,
    verify_wasm: false,
    scorm2004: true,
    security: false,
    release: false,
  })
})

test("player and package component edits trigger the SCORM 2004 replay", () => {
  for (const path of [
    "src/pages/learn/Player.vue",
    "src/components/course/package/PackageFrame.vue",
    "tests/desktop-ui/packageHarness.ts",
    "tests/desktop-ui/scorm2004-conformance.spec.ts",
  ]) {
    const result = classifyChangedFiles([path])
    assert.equal(result.frontend, true, path)
    assert.equal(result.scorm2004, true, path)
    assert.equal(result.backend, false, path)
  }
})

test("the vendored SCORM runtime runs SCORM 2004, frontend, backend and mobile gates", () => {
  assert.deepEqual(classifyChangedFiles(["src-tauri/resources/scorm-again/scorm12.min.js"]), {
    backend: true,
    frontend: true,
    mobile: true,
    android_grader: true,
    verify_wasm: false,
    scorm2004: true,
    security: true,
    release: false,
  })
})

test("the package wrapper and bootstrap run SCORM 2004, frontend, backend and mobile gates", () => {
  assert.deepEqual(classifyChangedFiles(["src-tauri/src/package_serving/wrapper.js"]), {
    backend: true,
    frontend: true,
    mobile: true,
    android_grader: true,
    verify_wasm: false,
    scorm2004: true,
    security: true,
    release: false,
  })
})

test("the player's fixture packages run the backend test that pins their descriptions", () => {
  for (const [path, scorm2004] of [
    ["tests/desktop-ui/package-player/package/quiz/index.html", false],
    ["tests/desktop-ui/package-isolation/package/peer.html", false],
    ["tests/desktop-ui/scorm12-conformance/package/imsmanifest.xml", false],
    ["tests/desktop-ui/package-player-2004/package/intro.html", false],
    ["tests/desktop-ui/scorm2004-conformance/adl/packages/SX-02/imsmanifest.xml", true],
    ["tests/desktop-ui/scorm2004-edition3/package/imsmanifest.xml", true],
  ]) {
    assert.deepEqual(classifyChangedFiles([path]), {
      backend: true,
      frontend: true,
      mobile: false,
      android_grader: false,
      verify_wasm: false,
      scorm2004,
      security: true,
      release: false,
    }, path)
  }
})

test("future committee world and core packages run backend gates without mobile", () => {
  for (const path of [
    "committee/runtime/src/main.rs",
    "world/controller/src/main.rs",
    "core/protocol/src/lib.rs",
  ]) {
    const result = classifyChangedFiles([path])
    assert.equal(result.backend, true, path)
    assert.equal(result.security, true, path)
    assert.equal(result.mobile, false, path)
  }
})

test("builtin plugin edits trigger backend, mobile and android grader", () => {
  const result = classifyChangedFiles(["plugins/builtin/mcq/manifest.json"])
  assert.equal(result.backend, true)
  assert.equal(result.mobile, true)
  assert.equal(result.android_grader, true)
  assert.equal(result.verify_wasm, false)
})

test("release-sensitive inputs retain their release classification", () => {
  assert.equal(classifyChangedFiles(["scripts/check.sh"]).release, true)
  assert.equal(classifyChangedFiles(["src-tauri/tauri.android.conf.json"]).release, true)
  assert.equal(classifyChangedFiles(["src-tauri/src/commands/mod.rs"]).release, true)
  assert.equal(classifyChangedFiles(["src-tauri/build.rs"]).release, true)
  for (const path of [
    "src-tauri/src/tutoring/media/mod.rs",
    "src-tauri/src/tutoring/media/android.rs",
    "src-tauri/src/tutoring/media/ios.rs",
  ]) {
    assert.equal(classifyChangedFiles([path]).release, true, path)
  }
  assert.equal(classifyChangedFiles(["src-tauri/src/tutoring/manager.rs"]).release, false)
})

test("files that pin what a release downloads run the release gates", () => {
  for (const path of [
    ".github/workflows/plugin-screens.yml",
    "Cargo.lock",
    "crates/tauri-plugin-mobile-push/ios/Package.swift",
    "docs/deeplink/well-known/assetlinks.json",
    "patches/ffmpeg-sys-next/build.rs",
    "src-tauri/gen/android/gradle/wrapper/gradle-wrapper.properties",
  ]) {
    assert.equal(classifyChangedFiles([path]).release, true, path)
  }
})
