const BACKEND_PREFIXES = [
  ".github/workflows/",
  "cli/",
  "committee/",
  "core/",
  "crates/",
  "patches/",
  "plugins/builtin/",
  "scripts/",
  "src-tauri/",
  // The player's fixture packages: a backend test pins their descriptions.
  "tests/desktop-ui/package-player/",
  "tests/desktop-ui/package-isolation/",
  "tests/desktop-ui/scorm12-conformance/",
  "tests/desktop-ui/package-player-2004/",
  "tests/desktop-ui/scorm2004-conformance/",
  "tests/desktop-ui/scorm2004-edition2/",
  "tests/desktop-ui/scorm2004-edition3/",
  "world/",
]

const BACKEND_FILES = new Set([".gitattributes", "Cargo.lock", "Cargo.toml"])
const FRONTEND_PREFIXES = [
  "src/",
  "tests/desktop-ui/",
  // The vendored SCORM runtime, the package wrapper and the bootstrap are
  // exercised by the browser checks.
  "src-tauri/resources/scorm-again/",
  "src-tauri/src/package_serving/",
]
const FRONTEND_FILES = new Set([
  "index.html",
  "package-lock.json",
  "package.json",
  "vite.config.ts",
  "playwright.config.ts",
])

// Workspace crates and inputs that `alexandria-node` (src-tauri) transitively
// compiles for iOS and Android. Excludes desktop/CLI-only crates (`cli/`,
// `crates/alexandria-mcp/`, `crates/alexandria-verify-wasm/`), desktop UI
// fixtures, and unrelated scripts.
const ALEXANDRIA_NODE_PREFIXES = [
  "src-tauri/",
  "patches/",
  "plugins/builtin/",
  "crates/alexandria-ai/",
  "crates/alexandria-decisions/",
  "crates/alexandria-learning-contracts/",
  "crates/alexandria-personhood/",
  "crates/alexandria-plugin-screens/",
  "crates/alexandria-studio/",
  "crates/alexandria-verify/",
  "crates/iroh-moq/",
  "crates/live/",
  "crates/moq-media/",
  "crates/tauri-plugin-mobile-push/",
]

const MOBILE_FILES = new Set([
  ".gitattributes",
  ".github/workflows/ci.yml",
  "Cargo.lock",
  "Cargo.toml",
  "scripts/test-swift-runtime.sh",
  "scripts/test_ios_system_configuration.py",
])

const ANDROID_GRADER_FILES = new Set([
  ".gitattributes",
  ".github/workflows/ci.yml",
  "Cargo.lock",
  "Cargo.toml",
  "scripts/ci/android-test-runner.sh",
])

const VERIFY_WASM_PREFIXES = [
  "crates/alexandria-verify/",
  "crates/alexandria-verify-wasm/",
]

const VERIFY_WASM_FILES = new Set([
  ".gitattributes",
  ".github/workflows/ci.yml",
  "Cargo.lock",
  "Cargo.toml",
])

// Inputs that can affect the SCORM 2004 ADL conformance replay (runtime,
// serving wrapper, player/package components, shared harness/types, and
// build/Playwright config). Unrelated Vue pages/styles skip the 30-min replay
// on PRs while main pushes still run the full suite.
const SCORM2004_PREFIXES = [
  "src-tauri/resources/scorm-again/",
  "src-tauri/src/package_serving/",
  "src/components/course/package/",
  "src/types/",
  "tests/desktop-ui/scorm2004-conformance/",
  "tests/desktop-ui/scorm2004-edition2/",
  "tests/desktop-ui/scorm2004-edition3/",
]

const SCORM2004_FILES = new Set([
  ".github/workflows/ci.yml",
  "index.html",
  "package-lock.json",
  "package.json",
  "playwright.config.ts",
  "vite.config.ts",
  "src/pages/learn/Player.vue",
  "src/composables/useLocalApi.ts",
  "src/composables/useProfiles.ts",
  "tests/desktop-ui/scorm2004-conformance.spec.ts",
  "tests/desktop-ui/adlLmsTest.ts",
  "tests/desktop-ui/packageHarness.ts",
  "tests/desktop-ui/packageBackend.ts",
  "tests/desktop-ui/packageOrigin.ts",
  "tests/desktop-ui/main.ts",
  "tests/desktop-ui/index.html",
])

function isTypeScriptConfig(path) {
  return /^tsconfig.*\.json$/.test(path)
}

function matchesAny(paths, files, prefixes, extra = () => false) {
  return paths.some(
    (path) =>
      files.has(path) ||
      prefixes.some((prefix) => path.startsWith(prefix)) ||
      extra(path),
  )
}

function isReleaseInput(path) {
  return (
    /^\.github\/workflows\/(?:release-|validate-)/.test(path) ||
    [
      ".gitattributes",
      ".github/workflows/ci.yml",
      ".github/workflows/desktop-shared.yml",
      ".github/workflows/mobile-shared.yml",
      ".github/workflows/plugin-screens.yml",
      // Versions and digests that the release tests check.
      "Cargo.lock",
      "crates/tauri-plugin-mobile-push/ios/Package.swift",
      "docs/deeplink/well-known/assetlinks.json",
      "patches/ffmpeg-sys-next/build.rs",
      "src-tauri/gen/android/gradle/wrapper/gradle-wrapper.properties",
      "package-lock.json",
      "package.json",
      "src-tauri/Cargo.toml",
      "src-tauri/build.rs",
      "src-tauri/src/commands/mod.rs",
    ].includes(path) ||
    path.startsWith("scripts/") ||
    // Which media adapter each platform's calls run on, and what it can do.
    path.startsWith("src-tauri/src/tutoring/media/") ||
    /^src-tauri\/tauri.*\.json$/.test(path)
  )
}

export function classifyChangedFiles(paths) {
  const backend = matchesAny(paths, BACKEND_FILES, BACKEND_PREFIXES)
  const frontend = matchesAny(paths, FRONTEND_FILES, FRONTEND_PREFIXES, isTypeScriptConfig)
  const mobile = matchesAny(paths, MOBILE_FILES, ALEXANDRIA_NODE_PREFIXES)
  const android_grader = matchesAny(paths, ANDROID_GRADER_FILES, ALEXANDRIA_NODE_PREFIXES)
  const verify_wasm = matchesAny(paths, VERIFY_WASM_FILES, VERIFY_WASM_PREFIXES)
  const scorm2004 = matchesAny(paths, SCORM2004_FILES, SCORM2004_PREFIXES, isTypeScriptConfig)
  return {
    backend,
    frontend,
    mobile,
    android_grader,
    verify_wasm,
    scorm2004,
    security: backend,
    release: paths.some(isReleaseInput),
  }
}

if (process.argv[1] && import.meta.url === new URL(process.argv[1], "file:").href) {
  const classification = classifyChangedFiles(process.argv.slice(2))
  for (const [surface, matched] of Object.entries(classification)) {
    process.stdout.write(`${surface}=${matched}\n`)
  }
}
