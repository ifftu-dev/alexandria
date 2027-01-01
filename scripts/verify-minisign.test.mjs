import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const tool = fileURLToPath(new URL("./ci/verify-minisign.mjs", import.meta.url));
const wrap = (...lines) => Buffer.from(`${lines.join("\n")}\n`).toString("base64");

function keyPair(id = "12345678") {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const raw = publicKey.export({ format: "der", type: "spki" }).subarray(-32);
  const encoded = Buffer.concat([Buffer.from(`Ed${id}`), raw]).toString("base64");
  return { id, privateKey, pubkey: wrap("untrusted comment: minisign public key", encoded) };
}

function signature({ id, privateKey }, bytes, comment = "timestamp:1\tfile:app") {
  const signed = sign(null, createHash("blake2b512").update(bytes).digest(), privateKey);
  const global = sign(null, Buffer.concat([signed, Buffer.from(comment)]), privateKey);
  return [
    "untrusted comment: signature from tauri secret key",
    Buffer.concat([Buffer.from(`ED${id}`), signed]).toString("base64"),
    `trusted comment: ${comment}`,
    global.toString("base64"),
  ];
}

function run(t, key, bytes, sig, command = tool, options = []) {
  const directory = mkdtempSync(join(tmpdir(), "minisign-"));
  t.after(() => rmSync(directory, { recursive: true }));
  const config = join(directory, "tauri.conf.json");
  const file = join(directory, "app.tar.gz");
  writeFileSync(config, JSON.stringify({ plugins: { updater: { pubkey: key.pubkey } } }));
  writeFileSync(file, bytes);
  if (sig !== null) writeFileSync(`${file}.sig`, sig);
  return spawnSync(process.execPath, [command, ...options, config, file], { encoding: "utf8" });
}

test("accepts a file signed by the pinned key", (t) => {
  const key = keyPair();
  const result = run(t, key, "installer", wrap(...signature(key, "installer")));
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /^verified .*app\.tar\.gz \(timestamp:1, file:app\)/);
});

test("accepts Windows line endings", (t) => {
  const key = keyPair();
  const sig = Buffer.from(`${signature(key, "installer").join("\r\n")}\r\n`).toString("base64");
  const result = run(t, key, "installer", sig);
  assert.equal(result.status, 0, result.stderr);
});

test("checks the signed name when asked", (t) => {
  const key = keyPair();
  const check = (comment) =>
    run(t, key, "installer", wrap(...signature(key, "installer", comment)), tool, ["--signed-name"]);
  const good = check("timestamp:1\tfile:app.tar.gz");
  assert.equal(good.status, 0, good.stderr);
  for (const comment of [
    "timestamp:1\tfile:app-1.2.2.tar.gz",
    "timestamp:1\tfile:app.tar.gz.old",
    "timestamp:1\tfile:app.tar.gz\tfile:other",
    "timestamp:1 file:app.tar.gz",
    "timestamp:1",
  ]) {
    const result = check(comment);
    assert.equal(result.status, 1, comment);
    assert.match(result.stderr, /it was signed as /, comment);
  }
});

test("runs the check when started through a symlink", (t) => {
  const key = keyPair();
  const directory = mkdtempSync(join(tmpdir(), "minisign-link-"));
  t.after(() => rmSync(directory, { recursive: true }));
  const link = join(directory, "verify.mjs");
  symlinkSync(tool, link);
  const result = run(t, key, "changed", wrap(...signature(key, "installer")), link);
  assert.equal(result.status, 1);
});

test("refuses anything else", (t) => {
  const key = keyPair();
  const lines = signature(key, "installer");
  const cases = [
    ["changed file", "installer!", wrap(...lines), /does not match the file/],
    ["another key", "installer", wrap(...signature(keyPair("87654321"), "installer")), /another key/],
    ["another key with the same id", "installer", wrap(...signature(keyPair(), "installer")), /does not match the file/],
    ["changed trusted comment", "installer", wrap(lines[0], lines[1], `${lines[2]}x`, lines[3]), /trusted comment/],
    ["no trusted comment", "installer", wrap(lines[0], lines[1]), /trusted comment/],
    ["text that is not a signature", "installer", "not a signature", /not valid base64/],
    ["base64 of other text", "installer", wrap("hello"), /not a minisign file/],
    ["a stray character", "installer", `!${wrap(...lines)}`, /not valid base64/],
    ["a stray character inside", "installer", wrap(lines[0], `*${lines[1]}`, lines[2], lines[3]), /not valid base64/],
    ["a line break after it", "installer", `${wrap(...lines)}\n`, /not valid base64/],
    ["a space before it", "installer", ` ${wrap(...lines)}`, /not valid base64/],
    ["an empty signature", "installer", "", /not a minisign file/],
    ["no signature file", "installer", null, /ENOENT/],
  ];
  for (const [name, bytes, sig, expected] of cases) {
    const result = run(t, key, bytes, sig);
    assert.equal(result.status, 1, name);
    assert.match(result.stderr, expected, name);
  }
  assert.throws(() => execFileSync(process.execPath, [tool], { stdio: "pipe" }), /usage/);
});
