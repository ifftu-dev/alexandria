#!/usr/bin/env python3
"""Generate docs/database-schema.md from the baseline schema.

The document is derived from `src-tauri/src/db/schema.rs`, never edited by
hand: the previous version described a 94-migration chain for weeks after
that chain was deleted. Applying the baseline to an in-memory SQLite database
and reading `sqlite_master` back gives the same view the app has.

    python3 scripts/db/generate-schema-doc.py          # rewrite the doc
    python3 scripts/db/generate-schema-doc.py --check  # exit 1 if it is stale

Only the Python standard library is needed. SQLCipher is not: the baseline is
plain SQL and the encryption is applied per profile at open time.
"""

import json
import re
import sqlite3
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCHEMA = ROOT / "src-tauri" / "src" / "db" / "schema.rs"
RUNNER = ROOT / "src-tauri" / "src" / "db" / "mod.rs"
TESTS = ROOT / "src-tauri" / "src" / "db" / "schema_tests.rs"
DOC = ROOT / "docs" / "database-schema.md"

# Migration SQL that lives outside schema.rs, keyed by the expression used in
# the MIGRATIONS list. An entry the generator cannot resolve is an error, not a
# gap: a document missing a migration would describe a schema no build has.
EXTERNAL_SOURCES = {
    "alexandria_studio::keyword_search::SCHEMA": ROOT / "crates" / "alexandria-studio" / "src" / "keyword_search_schema.sql",
    "MIGRATION_003_PERSONHOOD": ROOT / "crates" / "alexandria-personhood" / "src" / "schema.sql",
    "alexandria_studio::store::SCHEMA": ROOT / "crates" / "alexandria-studio" / "src" / "schema.sql",
}

# Domain assignment by name. Every table must match exactly one rule; the
# generator fails otherwise, so a new table has to be placed deliberately.
DOMAINS = [
    ("Private synthetic receipts", r"^personhood_private_challenges$"),
    ("Identity", r"^local_identity$"),
    ("Guardianship", r"^guardian_"),
    ("Family planner", r"^family_"),
    ("Child safety", r"^(safety_|blocked_hosts$|tutor_room_approvals$)"),
    ("Palette search", r"^(keyword|meaning)_"),
    ("Taxonomy", r"^(subject_fields|subjects|skills|skill_prerequisites|skill_relations|taxonomy_versions)$"),
    ("Courses and learning", r"^(courses|course_chapters|course_elements|element_skill_tags|enrollments|enrollment_bookmarks|element_progress|course_notes|course_staff_lists|course_staff_grants|course_staff_handoffs|learner_saved_questions|reading_positions|video_chapters|video_bucket_signals|catalog)$"),
    ("Copying checks", r"^course_(prints|marks|marks_sample|overlaps)$"),
    ("Assessments", r"^(question_banks|assessment_items|assessment_item_skills|assessment_item_probes|assessment_attempts|assessment_probes|attempt_items|hosted_attempt_keys|hosted_attempt_organisations)$"),
    ("Goals", r"^goal_template"),
    ("Community plugins", r"^(plugin_|irl_|element_submissions$)"),
    ("Verifiable credentials", r"^(key_registry|credentials|credential_status_lists|credential_anchors|anchor_batches|anchor_receipts|anchor_observations|credentials_pending_verification|credential_allowlist|presentations_seen|pinboard_observations|exchange_requests)$"),
    ("Chain journal", r"^chain_submission"),
    ("Completion and endorsements", r"^(completion_|course_completion_endorsements$)"),
    ("Discussions", r"^(opinions|discussion_)"),
    ("Development test data", r"^(demo_opinion_examples|developer_discussion_drafts)$"),
    ("Test councils", r"^council"),
    ("Decision diagnostics", r"^decision_shadow_samples$"),
    ("Reputation", r"^(reputation_|derived_skill_)"),
    ("Integrity (Sentinel)", r"^(integrity_|sentinel_)"),
    ("Interviews", r"^interview_"),
    ("Hiring answers", r"^hiring_responses$"),
    ("Openings and applications", r"^(opportunities|employer_facts|applications|application_|hiring_messages$|no_show_reports$)"),
    ("Organisation access", r"^(org_descriptors|org_grants|org_grant_requests|listing_publications)$"),
    ("Organizations and role assessments", r"^(organizations|role_assessments)$"),
    ("Classrooms and tutoring", r"^(classroom|tutoring_)"),
    ("Genesis trust", r"^governance_genesis_trust_anchors$"),
    ("P2P, content and sync", r"^(peers|pins|sync_log|devices|sync_state|sync_queue|pending_pairings|dht_records|peer_profiles|username_claims|content_mappings|stake_pubkey_registry)$"),
    ("Online status", r"^presence_"),
    ("Settings", r"^app_settings$"),
    ("Search history", r"^search_history$"),
    ("Instructor studio", r"^(studio_|course_tutor_policies$|course_lesson_feedback$)"),
    ("AI chat", r"^(chat_|learning_memory$|ai_connection_approvals$)"),
    ("Notifications", r"^(notification|push_)"),
    ("Standards packages", r"^(packages|package_attempts|package_activity_state|package_sequencing_state)$"),
    ("Learning records", r"^(learning_records|learning_record_outbox|learning_record_tombstones|unit_statement_outbox)$"),
    ("Record sending", r"^(record_recipients|record_destinations|record_destination_secrets|record_destination_requests|record_destination_request_secrets|record_access_log)$"),
    ("cmi5 sessions", r"^(cmi5_sessions|cmi5_statements|xapi_documents)$"),
]


def migrations():
    """Every (version, name, sql) in the order the runner applies them."""
    text = SCHEMA.read_text()
    listing = text.split("pub const MIGRATIONS", 1)[1].split("];", 1)[0]
    listing = re.sub(r"^\s*//.*$", "", listing, flags=re.M)
    quoted = r'"(?:[^"\\]|\\.)*"'
    entry = re.compile(
        rf'\s*\(\s*(\d+),\s*({quoted}),\s*'
        rf'(include_str!\(\s*{quoted}\s*\)|{quoted}|[A-Za-z_][A-Za-z0-9_:]*)'
        r'\s*,?\s*\)\s*,?'
    )
    resolved = []
    remaining = listing.split("= &[", 1)[1]
    while remaining.strip():
        match = entry.match(remaining)
        if not match:
            sys.exit(f"unsupported migration entry: {remaining.strip()[:160]}")
        version, encoded_name, source = match.groups()
        name = json.loads(encoded_name)
        local = re.search(rf'const {re.escape(source)}: &str = r#"(.*?)"#;', text, re.S)
        if source.startswith('"'):
            # Rust string literals allow literal newlines as well as escaped quotes.
            sql = json.loads(source, strict=False)
        elif source.startswith("include_str!"):
            path = json.loads(re.search(quoted, source).group())
            sql = (SCHEMA.parent / path).read_text()
        elif local:
            sql = local.group(1)
        elif source in EXTERNAL_SOURCES:
            sql = EXTERNAL_SOURCES[source].read_text()
        else:
            sys.exit(f"migration {version} ({name}) uses {source}, which this generator cannot resolve")
        resolved.append((int(version), name, sql))
        remaining = remaining[match.end():]
    if not resolved:
        sys.exit("no migrations found in schema.rs")
    return resolved


def const(path, name):
    match = re.search(rf"pub const {name}: [^=]+= ([^;]+);", path.read_text())
    if not match:
        sys.exit(f"{name} not found in {path}")
    return match.group(1).strip().strip('"')


def forbidden_tables():
    text = TESTS.read_text()
    block = text.split("const FORBIDDEN_TABLES", 1)[1].split("];", 1)[0]
    return re.findall(r'"([a-z_]+)"', block)


def inventory():
    conn = sqlite3.connect(":memory:")
    for _, _, sql in migrations():
        conn.executescript(sql)
    tables = {}
    # FTS5 keeps its index in shadow tables named after the virtual table.
    # They are SQLite's storage, not schema anyone writes, so only the
    # virtual table is documented.
    virtual = [
        r[0] for r in conn.execute(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND sql LIKE 'CREATE VIRTUAL TABLE%'"
        )
    ]
    shadows = {f"{v}_{s}" for v in virtual for s in ("data", "idx", "content", "docsize", "config")}
    for name, sql in conn.execute(
        "SELECT name, sql FROM sqlite_master WHERE type = 'table' "
        "AND name NOT LIKE 'sqlite_%' ORDER BY name"
    ):
        if name in shadows:
            continue
        comments = {}
        for line in sql.split("\n"):
            match = re.match(r"\s*([a-z_]+)\s.*?--\s*(.+)$", line)
            if match:
                comments[match.group(1)] = match.group(2).strip()
        columns = [
            {"name": r[1], "type": r[2], "notnull": bool(r[3]), "default": r[4], "pk": bool(r[5])}
            for r in conn.execute(f"PRAGMA table_info({name})")
        ]
        fks = [
            {"col": r[3], "ref": r[2], "refcol": r[4] or "id"}
            for r in conn.execute(f"PRAGMA foreign_key_list({name})")
        ]
        tables[name] = {"columns": columns, "fks": fks, "comments": comments}
    indexes = [
        r[0]
        for r in conn.execute(
            "SELECT name FROM sqlite_master WHERE type = 'index' AND name NOT LIKE 'sqlite_%'"
        )
    ]
    views = dict(conn.execute("SELECT name, sql FROM sqlite_master WHERE type = 'view'"))
    triggers = [r[0] for r in conn.execute("SELECT name FROM sqlite_master WHERE type = 'trigger' ORDER BY name")]
    return tables, indexes, views, triggers


def domain_of(name):
    matches = [d for d, pattern in DOMAINS if re.search(pattern, name)]
    if len(matches) != 1:
        sys.exit(f"table {name} matches {matches or 'no'} domain rules; it must match exactly one")
    return matches[0]


def render_column(col, fks, comments):
    parts = [f"`{col['name']}`", col["type"] or "ANY"]
    if col["pk"]:
        parts.append("PK")
    elif col["notnull"]:
        parts.append("NOT NULL")
    if col["default"] is not None:
        parts.append(f"default `{col['default']}`")
    for fk in fks:
        if fk["col"] == col["name"]:
            parts.append(f"→ `{fk['ref']}.{fk['refcol']}`")
    line = " ".join(parts)
    if col["name"] in comments:
        line += f" — {comments[col['name']]}"
    return line


def render(tables, indexes, views, triggers):
    app_id = const(RUNNER, "SCHEMA_APPLICATION_ID")
    epoch = const(RUNNER, "SCHEMA_EPOCH")
    family = const(RUNNER, "SCHEMA_FAMILY")
    forbidden = forbidden_tables()

    by_domain = {}
    for name in tables:
        by_domain.setdefault(domain_of(name), []).append(name)

    out = []
    w = out.append
    w("# Database Schema")
    w("")
    w("Status: live")
    w("")
    w("> Alexandria — SQLite (local-first)")
    w("")
    w("> **Generated** from `src-tauri/src/db/schema.rs` by")
    w("> `scripts/db/generate-schema-doc.py`. Do not edit by hand; regenerate, or run")
    w("> it with `--check` to see whether this file is stale.")
    w("")
    w("**Engine**: SQLCipher (rusqlite, `bundled-sqlcipher`) — each profile is its own encrypted database, opened with `PRAGMA key`.")
    applied = migrations()
    w(f"**Schema**: {len(applied)} migrations from a baseline, family `{family}`, epoch {epoch}.")
    w(f"**Objects**: {len(tables)} tables, {len(indexes)} indexes, {len(views)} {'view' if len(views) == 1 else 'views'}, {len(triggers)} triggers.")
    w("")
    w("---")
    w("")
    w("## How the schema is managed")
    w("")
    w("Migration 1, `MIGRATION_001_BASELINE`, creates the core schema. It replaced a")
    w("chain of 94 migrations: that chain was replayed into a database, the result")
    w("was dumped, the retired tables and columns were removed, and parity was checked")
    w("object by object. Later migrations append to it. The runner in `db/mod.rs`")
    w("applies them atomically, one transaction each, records them in `_migrations`,")
    w("and requires a database's history to be an exact prefix of this list:")
    w("")
    for version, name, _ in applied:
        w(f"{version}. `{name}`")
    w("")
    w("A database is stamped with its schema family before any normal query runs:")
    w("")
    w(f"- `PRAGMA application_id` = `{app_id}` — the first four bytes of `sha256(\"{family}\")`, masked positive. A file carrying any other value was written by something else.")
    w(f"- `PRAGMA user_version` = `{epoch}` — the family epoch. A new baseline bumps it; ordinary migrations never do.")
    w(f"- `_schema_identity` — one row naming the family and epoch, so a refusal can say what a file belongs to.")
    w("")
    w("`validate_or_stamp_identity` in `db/mod.rs` stamps an empty file and refuses")
    w("everything else that does not match: a file with tables but no stamp (the old")
    w("chain), a foreign `application_id`, an epoch ahead of this build, an epoch")
    w("behind it, or a header that disagrees with `_schema_identity`. A refusal")
    w("never converts or deletes the file. Pre-launch data is disposable, which is")
    w("why there is no upgrade path from the old chain.")
    w("")
    w("## Deliberately absent")
    w("")
    w("These tables existed in the old chain and are not created by the baseline.")
    w("Each lost the code that gave it authority; `forbidden_tables_are_absent` in")
    w("`db/schema_tests.rs` fails if one returns.")
    w("")
    for name in forbidden:
        w(f"- `{name}`")
    w("")
    w("Columns dropped with them: `local_identity.account_role` (superseded by the")
    w("`account_roles` set) and the CIP-68 columns on `reputation_snapshots`")
    w("(`policy_id`, `ref_asset_name`, `user_asset_name`, `snapshot_format`,")
    w("`snapshot_scope`).")
    w("")
    w("---")
    w("")
    w("## Design principles")
    w("")
    w("- **Deterministic IDs**: most entities use `hex(blake2b_256(parts.join(\"|\")))` rather than generated UUIDs.")
    w("- **Singleton identity per profile**: `local_identity` has `CHECK (id = 1)`. Each profile is its own database file, so the singleton is per profile, not per device.")
    w("- **No server tables**: the app is profile-based and local-first.")
    w("- **External content**: course content, published profiles and evidence bundles live in the iroh content store as BLAKE3-addressed blobs; SQLite holds metadata, references and caches.")
    w("- **Standards packages**: a package archive lives in the content store, or as a draft in the profile's `packages/` directory, and its extracted files in `packagecache/`; SQLite holds package descriptions and attempt state.")
    w("- **Package results never reach grading**: the four `package_element_*` triggers refuse a submission, a skill tag, a plugin or a plugin configuration on a package element, because a package's result is a self-report from untrusted script.")
    w("- **Text timestamps**: ISO-8601 `TEXT`, for portability and inspection.")
    w("- **Canonical source**: exact DDL, defaults, `CHECK` constraints and indexes are in `src-tauri/src/db/schema.rs`. This document is a rendering of it.")
    w("")
    w("---")
    w("")
    w("## Tables by domain")
    w("")
    for domain, _ in DOMAINS:
        names = by_domain.get(domain)
        if not names:
            continue
        w(f"### {domain} ({len(names)})")
        w("")
        for name in names:
            t = tables[name]
            w(f"#### `{name}`")
            w("")
            for col in t["columns"]:
                w(f"- {render_column(col, t['fks'], t['comments'])}")
            w("")
    w("---")
    w("")
    w("## View and triggers")
    w("")
    for name, sql in views.items():
        w(f"**`{name}`**")
        w("")
        w("```sql")
        w(sql.strip() + ";")
        w("```")
        w("")
    w("Triggers: " + ", ".join(f"`{t}`" for t in triggers) + ".")
    w("")
    w("---")
    w("")
    w("## Entity relationships")
    w("")
    w("Every foreign key in the baseline, parent to child.")
    w("")
    w("```mermaid")
    w("erDiagram")
    seen = set()
    for name in tables:
        for fk in tables[name]["fks"]:
            edge = (fk["ref"], name, fk["col"])
            if edge in seen:
                continue
            seen.add(edge)
            w(f"    {fk['ref']} ||--o{{ {name} : {fk['col']}")
    w("```")
    w("")
    return "\n".join(out)


def main():
    text = render(*inventory())
    if "--check" in sys.argv:
        if DOC.read_text() != text:
            sys.exit(f"{DOC.relative_to(ROOT)} is stale; regenerate it")
        print("database-schema.md is current")
        return
    DOC.write_text(text)
    print(f"wrote {DOC.relative_to(ROOT)} ({text.count(chr(10))} lines)")


if __name__ == "__main__":
    main()
