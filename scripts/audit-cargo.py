"""Audit all dependencies, accounting for the verified zbus 5 backport."""

import hashlib
import subprocess
import tomllib
from pathlib import Path


def has_header_fix():
    # cargo-audit matches by name and version even for local patches.
    # Fall back to the full audit if any other zbus enters the lockfile.
    packages = tomllib.loads(Path("Cargo.lock").read_text())["package"]
    zbus = [p for p in packages if p["name"] == "zbus"]
    if len(zbus) != 1 or zbus[0]["version"] != "5.17.0" or "source" in zbus[0]:
        return False
    manifest = tomllib.loads(Path("Cargo.toml").read_text())
    if manifest["patch"]["crates-io"].get("zbus") != {"path": "patches/zbus"}:
        return False
    digest = hashlib.sha256()
    for name in ("field_code.rs", "fields.rs", "header.rs"):
        digest.update((Path("patches/zbus/src/message") / name).read_bytes())
    return digest.hexdigest() == "bca65b3159ad8fe3c5cb5b8dd994eafa1de1ce2d559c14fa6fe6ddbb30cd9e34"


if __name__ == "__main__":
    args = ["cargo", "audit", "--file", "Cargo.lock"]
    if has_header_fix():
        print("Verified local zbus header backport for RUSTSEC-2026-0724", flush=True)
        args.extend(["--ignore", "RUSTSEC-2026-0724"])
    raise SystemExit(subprocess.call(args))
