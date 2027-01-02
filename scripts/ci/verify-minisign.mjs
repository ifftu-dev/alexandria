#!/usr/bin/env node
// Check Tauri updater signatures against the public key the app pins.
//
//   verify-minisign.mjs [--signed-name] TAURI_CONF FILE...
//
// For each FILE, FILE.sig must hold a minisign signature of FILE's bytes made
// with the key in TAURI_CONF's plugins.updater.pubkey. With --signed-name, the
// name Tauri signed along with the bytes must be FILE's own. Exits non-zero at
// the first file that does not verify. Uses only Node's own crypto.

import { createHash, createPublicKey, verify } from "node:crypto";
import { createReadStream, readFileSync, realpathSync } from "node:fs";
import { basename } from "node:path";
import { pipeline } from "node:stream/promises";
import { pathToFileURL } from "node:url";

// SubjectPublicKeyInfo header of a raw Ed25519 public key.
const ED25519_SPKI = Buffer.from("302a300506032b6570032100", "hex");

// Buffer.from skips characters that are not base64; the updater does not.
function base64(text, what) {
  if (!/^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$/.test(text)) {
    throw new Error(`${what} is not valid base64`);
  }
  return Buffer.from(text, "base64");
}

// Tauri wraps whole minisign text files in one line of base64. Like the updater,
// this takes no whitespace around it.
function unwrap(encoded, what) {
  const text = base64(encoded, what).toString("utf8");
  if (!text.startsWith("untrusted comment: ")) throw new Error(`${what} is not a minisign file`);
  return text.trimEnd().split(/\r?\n/);
}

function decode(line, length, what) {
  const bytes = base64(line ?? "", what);
  if (bytes.length !== length) throw new Error(`${what} has the wrong length`);
  return bytes;
}

export function parsePublicKey(encoded) {
  const bytes = decode(unwrap(encoded, "the public key")[1], 42, "the public key");
  if (bytes.toString("latin1", 0, 2) !== "Ed") throw new Error("the public key is not Ed25519");
  return {
    id: bytes.subarray(2, 10),
    key: createPublicKey({
      key: Buffer.concat([ED25519_SPKI, bytes.subarray(10)]),
      format: "der",
      type: "spki",
    }),
  };
}

export function parseSignature(encoded) {
  const lines = unwrap(encoded, "the signature");
  const bytes = decode(lines[1], 74, "the signature");
  // "ED" signs the BLAKE2b-512 of the file, which is what Tauri writes.
  if (bytes.toString("latin1", 0, 2) !== "ED") throw new Error("the signature is not prehashed Ed25519");
  const prefix = "trusted comment: ";
  if (lines.length !== 4 || !lines[2].startsWith(prefix)) {
    throw new Error("the signature has no trusted comment");
  }
  return {
    id: bytes.subarray(2, 10),
    signature: bytes.subarray(10),
    comment: lines[2].slice(prefix.length),
    commentSignature: decode(lines[3], 64, "the trusted comment signature"),
  };
}

export async function verifyFile(path, encodedSignature, publicKey) {
  const signed = parseSignature(encodedSignature);
  if (!signed.id.equals(publicKey.id)) throw new Error("the signature is from another key");
  const hash = createHash("blake2b512");
  await pipeline(createReadStream(path), hash);
  if (!verify(null, hash.digest(), publicKey.key, signed.signature)) {
    throw new Error("the signature does not match the file");
  }
  const comment = Buffer.concat([signed.signature, Buffer.from(signed.comment)]);
  if (!verify(null, comment, publicKey.key, signed.commentSignature)) {
    throw new Error("the signature does not match its trusted comment");
  }
  return signed.comment;
}

// Tauri's trusted comment is tab-separated: `timestamp:<seconds>`, `file:<name>`.
function checkSignedName(comment, name) {
  const files = comment.split("\t").filter((field) => field.startsWith("file:"));
  if (files.length !== 1 || files[0] !== `file:${name}`) {
    throw new Error(`it was signed as ${files.join(" and ") || "no file"}`);
  }
}

async function main(args) {
  const signedName = args[0] === "--signed-name";
  const [config, ...files] = signedName ? args.slice(1) : args;
  if (!config || files.length === 0) {
    throw new Error("usage: verify-minisign.mjs [--signed-name] TAURI_CONF FILE...");
  }
  const publicKey = parsePublicKey(JSON.parse(readFileSync(config, "utf8")).plugins.updater.pubkey);
  for (const file of files) {
    try {
      const comment = await verifyFile(file, readFileSync(`${file}.sig`, "utf8"), publicKey);
      if (signedName) checkSignedName(comment, basename(file));
      console.log(`verified ${file} (${comment.replace("\t", ", ")})`);
    } catch (error) {
      throw new Error(`${file}: ${error.message}`);
    }
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  main(process.argv.slice(2)).catch((error) => {
    console.error(error.message);
    process.exitCode = 1;
  });
}
