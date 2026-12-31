import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { test } from "node:test";
import vm from "node:vm";

const root = process.cwd();
const script = fs.readFileSync(path.join(root, "scripts/check-tauri-commands.mjs"), "utf8")
  .replace(/^import .*;\n/gm, "");

function runGuard(overrides = {}) {
  const messages = [];
  let exitCode = 0;
  const exit = Symbol("guard exit");
  try {
    vm.runInNewContext(script, {
      fs: {
        readdirSync: fs.readdirSync,
        readFileSync(file, encoding) {
          const original = fs.readFileSync(file, encoding);
          const override = overrides[path.relative(root, file)];
          return override ? override(original) : original;
        },
        mkdirSync: fs.mkdirSync,
        writeFileSync: fs.writeFileSync,
      },
      path,
      process: {
        cwd: () => root,
        argv: [],
        exit(code) { exitCode = code; throw exit; },
      },
      console: {
        log: message => messages.push(message),
        error: message => messages.push(message),
      },
    });
  } catch (error) {
    if (error !== exit) throw error;
  }
  return { exitCode, output: messages.join("\n") };
}

function removeLease(source) {
  const scoped = "use crate::profile::scope::ProfileState as State;";
  assert.ok(source.includes(scoped), "fixture must remove a real lease");
  return source.replace(scoped, "use tauri::State;");
}

test("current command scope policy passes", () => {
  assert.equal(runGuard().exitCode, 0);
});

test("removing a backend command lease fails the guard", () => {
  const result = runGuard({ "src-tauri/src/commands/settings.rs": removeLease });
  assert.equal(result.exitCode, 1);
  assert.match(result.output, /Profile scope mismatch: settings.rs::/);
});

test("mobile-only scope regressions are checked on desktop", () => {
  // classroom.rs carries `#[cfg(not(desktop))]` call stubs that a desktop
  // build never compiles; the guard reads the source, so they are checked too.
  const result = runGuard({ "src-tauri/src/commands/classroom.rs": removeLease });
  assert.equal(result.exitCode, 1);
  assert.match(result.output, /Profile scope mismatch: classroom.rs::/);
});

test("new unexplained exemptions fail the guard", () => {
  const result = runGuard({
    "src/composables/profile-command-policy.json": source => {
      const policy = JSON.parse(source);
      policy.unscoped_commands.check_health = "";
      return JSON.stringify(policy);
    },
  });
  assert.equal(result.exitCode, 1);
  assert.match(result.output, /Invalid or unexplained profile-scope exemption: check_health/);
});

test("direct frontend transport imports fail the guard", () => {
  const result = runGuard({
    "src/App.vue": source => "import { invoke as bypass } from '@tauri-apps/api/core'\n" + source,
  });
  assert.equal(result.exitCode, 1);
  assert.match(result.output, /Direct frontend IPC bypasses the session bridge: src\/App.vue/);
});

test("stale generated command names fail the guard", () => {
  const result = runGuard({
    "src/generated/tauri-commands.ts": source => source.replace('  "check_health",\n', ""),
  });
  assert.equal(result.exitCode, 1);
  assert.match(result.output, /Generated command names are stale/);
});

test("retired authority commands cannot be registered again", () => {
  const result = runGuard({
    "src-tauri/src/lib.rs": source => source.replace(
      "commands::health::check_health,",
      "commands::health::check_health,\n            commands::plugins::plugin_ingest_attestation,",
    ),
  });
  assert.equal(result.exitCode, 1);
  assert.match(result.output, /Retired authority commands restored/);
  assert.match(result.output, /plugin_ingest_attestation/);
});

test("stale generated chat vocabulary fails the guard", () => {
  const result = runGuard({
    "src/generated/chat-vocab.ts": source => source.replace('  "rate_limited",\n', ""),
  });
  assert.equal(result.exitCode, 1);
  assert.match(result.output, /Generated chat vocabulary is stale/);
});

test("stale generated notification vocabulary fails the guard", () => {
  const result = runGuard({
    "src/generated/notification-vocab.ts": source => source.replace('  "offer_sent",\n', ""),
  });
  assert.equal(result.exitCode, 1);
  assert.match(result.output, /Generated notification vocabulary is stale/);
});

test("a notification snapshot missing the notification kinds fails the guard", () => {
  const result = runGuard({
    "scripts/notification-vocab.json": source => {
      const snapshot = JSON.parse(source);
      delete snapshot.notification_kinds;
      return JSON.stringify(snapshot);
    },
  });
  assert.equal(result.exitCode, 1);
  assert.match(result.output, /notification-vocab\.json.*notification_kinds/);
});

test("a broken notification snapshot leaves the chat vocabulary checked", () => {
  const result = runGuard({
    "scripts/notification-vocab.json": () => "{}",
    "src/generated/chat-vocab.ts": source => source.replace('  "rate_limited",\n', ""),
  });
  assert.equal(result.exitCode, 1);
  assert.match(result.output, /Generated chat vocabulary is stale/);
});

test("a snapshot missing a vocabulary fails the guard", () => {
  const result = runGuard({
    "scripts/chat-vocab.json": source => {
      const snapshot = JSON.parse(source);
      delete snapshot.reply_fence_tags;
      return JSON.stringify(snapshot);
    },
  });
  assert.equal(result.exitCode, 1);
  assert.match(result.output, /chat-vocab\.json.*reply_fence_tags/);
});

test("an empty host list is allowed but an empty union-backed list is not", () => {
  const emptied = (key) => (source) => {
    const snapshot = JSON.parse(source);
    snapshot[key] = [];
    return JSON.stringify(snapshot);
  };
  const hosts = runGuard({ "scripts/chat-vocab.json": emptied("restricts_apps_for_minors_hosts") });
  assert.doesNotMatch(hosts.output, /Cannot render the chat vocabulary/);
  const fences = runGuard({ "scripts/chat-vocab.json": emptied("reply_fence_tags") });
  assert.equal(fences.exitCode, 1);
  assert.match(fences.output, /chat-vocab\.json.*reply_fence_tags/);
});

test("a module outside the commands layer that imports it fails the guard", () => {
  const result = runGuard({
    "src-tauri/src/ai_access.rs": source => "use crate::commands::health;\n" + source,
  });
  assert.equal(result.exitCode, 1);
  assert.match(result.output, /imports the commands layer: src-tauri\/src\/ai_access\.rs:1/);
});

test("a grouped or nested commands import fails the guard too", () => {
  const grouped = runGuard({
    "src-tauri/src/ai_chat/action.rs": source => "use crate::{\n    commands,\n    db,\n};\n" + source,
  });
  assert.equal(grouped.exitCode, 1);
  assert.match(grouped.output, /imports the commands layer: src-tauri\/src\/ai_chat\/action\.rs:2/);
  const nested = runGuard({
    "src-tauri/src/db/scoring_inputs.rs": source =>
      source + "\nfn sideways() { let _ = crate::commands::credentials::now_rfc3339(); }\n",
  });
  assert.equal(nested.exitCode, 1);
  assert.match(nested.output, /imports the commands layer: src-tauri\/src\/db\/scoring_inputs\.rs:\d+/);
});

test("comments may name the commands layer, and lib.rs may use it", () => {
  const result = runGuard({
    "src-tauri/src/ai_access.rs": source =>
      "//! Called from `commands::ai_chat`.\n/* see crate::commands::studio */\n" + source,
  });
  assert.equal(result.exitCode, 0, result.output);
});

test("commands after a nested group in a crate import fails the guard", () => {
  const result = runGuard({
    "src-tauri/src/ai_access.rs": source =>
      "use crate::{db::{executor::{DatabaseWorkload}, Database}, commands};\n" + source,
  });
  assert.equal(result.exitCode, 1);
  assert.match(result.output, /imports the commands layer: src-tauri\/src\/ai_access\.rs:1/);
});

test("a renamed super or self commands import fails the guard", () => {
  for (const line of [
    "use super::commands as cmd;",
    "use super::super::commands;",
    "use self::commands as c;",
  ]) {
    const result = runGuard({
      "src-tauri/src/ai_chat/action.rs": source => line + "\n" + source,
    });
    assert.equal(result.exitCode, 1, line);
    assert.match(result.output, /imports the commands layer: src-tauri\/src\/ai_chat\/action\.rs:1/, line);
  }
});

test("a URL string before a real import on the same line still fails the guard", () => {
  const result = runGuard({
    "src-tauri/src/ai_access.rs": source =>
      source + '\nconst SITE: &str = "https://example.org"; use crate::commands::health;\n',
  });
  assert.equal(result.exitCode, 1);
  assert.match(result.output, /imports the commands layer: src-tauri\/src\/ai_access\.rs:\d+/);
});

test("a comment opener inside a string does not hide a later import", () => {
  const result = runGuard({
    "src-tauri/src/ai_access.rs": source =>
      source + '\nconst GLOB: &str = "/*";\nuse crate::commands::health;\nconst END: &str = "*/";\n',
  });
  assert.equal(result.exitCode, 1);
  assert.match(result.output, /imports the commands layer: src-tauri\/src\/ai_access\.rs:\d+/);
});

test("strings, raw strings, chars and nested comments may name the commands layer", () => {
  const result = runGuard({
    "src-tauri/src/ai_access.rs": source =>
      source +
      '\nfn log_it() { log::info!("see commands::x"); let _ = r#"crate::commands::y "quoted""#; let _ = \'"\'; }\n' +
      "/* outer /* inner commands::health */ still a comment: crate::commands */\n",
  });
  assert.equal(result.exitCode, 0, result.output);
});

const lib = "src-tauri/src/lib.rs";
const manifest = "src-tauri/permissions/app-commands.toml";
const capability = "src-tauri/capabilities/default.json";

test("the permission manifest lists exactly the registered commands", () => {
  const names = file => [...fs.readFileSync(path.join(root, file), "utf8").matchAll(/^  "(\w+)",$/gm)].map(m => m[1]);
  assert.ok(names(manifest).length > 300);
  assert.deepEqual(names(manifest), names("src/generated/tauri-commands.ts"));

  const added = runGuard({
    [lib]: source => source.replace("commands::health::check_health,", "$&\n            commands::health::check_new_thing,"),
  });
  assert.equal(added.exitCode, 1);
  assert.match(added.output, /permission manifest is stale/);

  const removed = runGuard({ [manifest]: source => source.replace('  "check_health",\n', "") });
  assert.equal(removed.exitCode, 1);
  assert.match(removed.output, /permission manifest is stale/);
});

test("only the main window's own page is granted a capability", () => {
  const change = edit => runGuard({
    [capability]: source => {
      const value = JSON.parse(source);
      edit(value);
      return JSON.stringify(value);
    },
  });
  for (const edit of [
    c => { c.windows = ["main", "cmi5-unit-*"]; },
    c => { c.windows = ["*"]; },
    c => { c.webviews = ["*"]; },
    c => { c.remote = { urls: ["https://example.org"] }; },
  ]) {
    const result = change(edit);
    assert.equal(result.exitCode, 1);
    assert.match(result.output, /for the main window's own page only/);
  }
  const ungranted = change(c => { c.permissions = c.permissions.filter(p => p !== "allow-app-commands"); });
  assert.equal(ungranted.exitCode, 1);
  assert.match(ungranted.output, /no capability grants allow-app-commands/);
});

test("wry must be built from the patched copy", () => {
  const result = runGuard({
    "Cargo.lock": source => source.replace(
      /^(name = "wry"\nversion = "[^"]+"\n)/m,
      '$1source = "registry+https://github.com/rust-lang/crates.io-index"\n',
    ),
  });
  assert.equal(result.exitCode, 1);
  assert.match(result.output, /wry is not built from patches\/wry/);
});

// --- the command bridge ---------------------------------------------------

// A document with Tauri's own globals already in place, as its scripts leave
// them before the bridge runs.
function openDocument(address, { frame = false, os = "macos" } = {}) {
  const url = new URL(address);
  const sent = [];
  const window = {
    location: { protocol: url.protocol, host: url.host },
    ipc: { postMessage: data => sent.push(JSON.parse(data)) },
    __TAURI_INTERNALS__: { convertFileSrc: cmd => `ipc://localhost/${cmd}`, runCallback() {} },
  };
  window.top = frame ? {} : window;
  const context = {
    window,
    Headers,
    console,
    fetch: async (target, request) => {
      sent.push({ target, key: request.headers.get("Tauri-Invoke-Key") });
      return new Response("null", { headers: { "content-type": "application/json", "Tauri-Response": "ok" } });
    },
  };
  return { window, context, sent, os };
}

function runBridge(document) {
  const source = fs.readFileSync(path.join(root, "src-tauri/src/command_bridge.js"), "utf8")
    .replace("__APP_ADDRESSES__", JSON.stringify(["tauri://localhost", "http://localhost:5173"]))
    .replace("__OS_NAME__", JSON.stringify(document.os))
    .replace("__INVOKE_KEY__", '"key"');
  vm.runInNewContext(source, document.context);
  return document.window.__TAURI_INTERNALS__.postMessage;
}

const message = { cmd: "check_health", callback: 1, error: 2, payload: {} };

test("the app page gets the command bridge, embedded or from the dev server", () => {
  for (const address of ["tauri://localhost/home", "http://localhost:5173/"]) {
    const page = openDocument(address);
    runBridge(page)(message);
    assert.deepEqual(page.sent, [{ target: "ipc://localhost/check_health", key: "key" }]);
  }
  const android = openDocument("tauri://localhost/", { os: "android" });
  runBridge(android)(message);
  assert.equal(android.sent[0].cmd, "check_health");
  assert.equal(android.sent[0].__TAURI_INVOKE_KEY__, "key");
});

test("frames and pages that are not the app get no command bridge", () => {
  for (const [address, options] of [
    ["plugin://bafyplugin/ui/index.html", { frame: true }],
    ["http://plugin.localhost/bafyplugin/ui/index.html", { frame: true }],
    ["package://localhost/launch/index.html", { frame: true }],
    ["tauri://localhost/", { frame: true }],
    ["package://localhost/launch/index.html", {}],
    ["http://package.localhost/launch/index.html", {}],
    ["http://localhost:5174/", {}],
  ]) {
    assert.equal(runBridge(openDocument(address, options)), undefined, address);
  }
});

test("on Windows and Android main-frame scripts run in the main frame only", () => {
  const wry = file => fs.readFileSync(path.join(root, "patches/wry/src", file), "utf8");
  const [, format] = wry("lib.rs").match(/format!\("(if \(window[^"]*)", self\.script\)/);
  const script = format.replaceAll("\\n", "\n").replaceAll("{{", "{").replaceAll("}}", "}").replace("{}", "window.ran = true // note");
  const [, ipc] = wry("webview2/mod.rs").match(/r#"(.*Object\.defineProperty\(window, 'ipc'.*)"#/);
  for (const frame of [false, true]) {
    const window = {};
    window.top = frame ? {} : window;
    vm.runInNewContext(`${script}\n${ipc}`, { window });
    assert.equal(window.ran, frame ? undefined : true);
    assert.equal("ipc" in window, !frame);
  }
  assert.match(wry("webview2/mod.rs"), /init_script\.into_document_start_script\(\)/);
  assert.match(wry("android/main_pipe.rs"), /init_script\.into_document_start_script\(\)/);
  assert.match(wry("android/kotlin/RustWebViewClient.kt"), /isDocumentStartScriptEnabled \|\| !request\.isForMainFrame/);
  assert.match(wry("android/mod.rs"), /!is_document_start_script_enabled && custom_protocol == "tauri"/);
});
