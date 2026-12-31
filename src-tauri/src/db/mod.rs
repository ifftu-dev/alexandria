mod activation;
pub mod bundled;
pub(crate) mod executor;
pub(crate) mod governance_genesis;
pub(crate) mod opinion_eligibility;
pub mod schema;
#[cfg(test)]
mod schema_tests;
#[cfg(test)]
mod scoring_adversarial_tests;
pub(crate) mod scoring_inputs;

pub(crate) use activation::Activation;

use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior};
use std::path::Path;
use thiserror::Error;
use zeroize::Zeroizing;

#[derive(Error, Debug)]
pub enum DbError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("migration failed: {0}")]
    Migration(String),
    /// The file is not a profile database this build can open. Distinct from
    /// `Migration` because the caller's only remedy is to choose a different
    /// file or a different build — never to retry, and never to convert.
    #[error("unsupported profile database: {0}")]
    UnsupportedSchema(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}

/// Wraps a SQLite connection with Alexandria-specific operations.
pub struct Database {
    conn: Connection,
    activation: Activation,
}

impl Database {
    /// Open (or create) a SQLite database at the given path.
    ///
    /// The connection is Send but not Sync. Shared access requires an
    /// exclusive mutex; SQLite's serialized mode does not protect rusqlite's
    /// Rust-side connection state.
    pub fn open(path: &Path) -> Result<Self, DbError> {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_FULL_MUTEX;
        let conn = Connection::open_with_flags(path, flags)?;

        // Enable WAL mode for better concurrent read performance.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // Enable foreign keys.
        conn.pragma_update(None, "foreign_keys", "ON")?;

        Ok(Self {
            conn,
            activation: Activation::default(),
        })
    }

    /// Open (or create) a SQLCipher-encrypted database at the given path.
    ///
    /// The key MUST be set as the very first statement after open.
    /// Uses hex-encoded key format for SQLCipher: `PRAGMA key = "x'...'";`
    pub fn open_encrypted(path: &Path, key: &[u8; 32]) -> Result<Self, DbError> {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_FULL_MUTEX;
        // SQLite gives the WAL and shared-memory files the database's mode.
        alexandria_local::private_files::ensure_file(path)?;
        let conn = Connection::open_with_flags(path, flags)?;

        // Set the encryption key — MUST be the first PRAGMA after open.
        let key_hex = Zeroizing::new(hex::encode(key));
        let key_pragma = Zeroizing::new(format!("x'{}'", key_hex.as_str()));
        conn.pragma_update(None, "key", key_pragma.as_str())?;

        // Enable WAL mode for better concurrent read performance.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // Enable foreign keys.
        conn.pragma_update(None, "foreign_keys", "ON")?;

        Ok(Self {
            conn,
            activation: Activation::default(),
        })
    }

    /// Open an unencrypted in-memory database. Used by tests and by
    /// the offline credential bundle verifier — both want a fresh,
    /// transient store that holds nothing sensitive. The encrypted
    /// `open_encrypted` path stays the only way to open a persistent
    /// DB for real user data.
    pub fn open_in_memory() -> Result<Self, DbError> {
        let conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        Ok(Self {
            conn,
            activation: Activation::default(),
        })
    }

    /// Detect whether a database file is unencrypted (legacy).
    ///
    /// Tries to open the file without a key and read `sqlite_master`.
    /// Returns `true` if the database is readable without encryption.
    pub fn is_plaintext(path: &Path) -> bool {
        if !path.exists() {
            return false;
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_FULL_MUTEX;
        let conn = match Connection::open_with_flags(path, flags) {
            Ok(c) => c,
            Err(_) => return false,
        };
        conn.query_row("SELECT COUNT(*) FROM sqlite_master", [], |row| {
            row.get::<_, i64>(0)
        })
        .is_ok()
    }

    /// Run all schema migrations.
    pub fn run_migrations(&self) -> Result<(), DbError> {
        run_migrations_on_connection(&self.conn)?;
        self.activation.watch(&self.conn)?;
        Ok(())
    }

    #[cfg(test)]
    fn run_migrations_from(&self, migrations: &[(i64, &str, &str)]) -> Result<(), DbError> {
        run_migrations_from_connection(&self.conn, migrations).map(|_| ())
    }

    /// A handle on whether this profile is in use, readable without the
    /// database.
    pub(crate) fn activation(&self) -> Activation {
        self.activation.clone()
    }

    /// Whether this profile is in use, rather than waiting for its guardian,
    /// kept for the next reader unless a change is not committed yet.
    pub(crate) fn read_activation(&self) -> Result<bool, crate::outbound::Refusal> {
        if let Some(active) = self.activation.known() {
            return Ok(active);
        }
        let active = crate::outbound::active(&self.conn)?;
        if self.conn.is_autocommit() {
            self.activation.keep(active);
        }
        Ok(active)
    }

    /// Reads the activation again if this connection wrote it.
    pub(crate) fn renew_activation(&self) {
        if self.activation.forgotten() {
            let _ = self.read_activation();
        }
    }

    /// Get a reference to the underlying connection.
    pub fn conn(&self) -> &Connection {
        &self.conn
    }
}

/// Apply the shared, atomic migration runner to an externally owned connection.
/// Returns the number of migrations committed by this call.
pub fn run_migrations_on_connection(conn: &Connection) -> Result<usize, DbError> {
    #[cfg(test)]
    if let Some(count) = try_restore_migrated_in_memory_template(conn)? {
        return Ok(count);
    }
    run_migrations_from_connection(conn, schema::MIGRATIONS)
}

/// Fast path for tests: migrating a brand-new empty `:memory:` database runs
/// all 92 schema migrations from scratch (~0.3–1.5s each under SQLCipher), and
/// the test suite creates over a thousand of them. Run the real migration chain
/// once per test binary to build an immutable serialized page image, then
/// restore that exact image into subsequent empty `:memory:` connections via
/// `sqlite3_deserialize`. File-backed databases, non-empty databases, and custom
/// migration lists (`run_migrations_from`) always execute the SQL path directly.
#[cfg(test)]
fn try_restore_migrated_in_memory_template(conn: &Connection) -> Result<Option<usize>, DbError> {
    use std::sync::OnceLock;

    let is_in_memory = conn.path().is_none_or(str::is_empty);
    if !is_in_memory {
        return Ok(None);
    }
    let main_objects: i64 =
        conn.query_row("SELECT COUNT(*) FROM sqlite_master", [], |row| row.get(0))?;
    let temp_objects: i64 =
        conn.query_row("SELECT COUNT(*) FROM sqlite_temp_master", [], |row| {
            row.get(0)
        })?;
    if pragma_i32(conn, "application_id")? != 0
        || pragma_i32(conn, "user_version")? != 0
        || main_objects > 0
        || temp_objects > 0
    {
        return Ok(None);
    }

    static TEMPLATE: OnceLock<Result<Vec<u8>, String>> = OnceLock::new();
    let template = TEMPLATE
        .get_or_init(|| {
            let seed = Connection::open_in_memory().map_err(|e| e.to_string())?;
            seed.pragma_update(None, "foreign_keys", "ON")
                .map_err(|e| e.to_string())?;
            run_migrations_from_connection(&seed, schema::MIGRATIONS).map_err(|e| e.to_string())?;
            let data = seed
                .serialize(rusqlite::MAIN_DB)
                .map_err(|e| e.to_string())?;
            Ok(data.to_vec())
        })
        .as_ref()
        .map_err(|e| DbError::Migration(e.clone()))?;

    let len = template.len();
    let len_i64 = i64::try_from(len)
        .map_err(|_| DbError::Migration("serialized schema template exceeds i64::MAX".into()))?;
    // SAFETY: `conn` is an open, idle `:memory:` SQLite connection owned by the
    // caller (no active statements), `buf` is allocated via `sqlite3_malloc64`
    // and filled with `len` valid SQLite database bytes produced by
    // `Connection::serialize`, and `SQLITE_DESERIALIZE_FREEONCLOSE` hands
    // ownership of `buf` to SQLite (or we free it on error).
    unsafe {
        let buf = rusqlite::ffi::sqlite3_malloc64(len as u64).cast::<u8>();
        if buf.is_null() {
            return Err(DbError::Migration(
                "sqlite3_malloc64 failed while cloning schema template".into(),
            ));
        }
        std::ptr::copy_nonoverlapping(template.as_ptr(), buf, len);
        let flags = rusqlite::ffi::SQLITE_DESERIALIZE_FREEONCLOSE
            | rusqlite::ffi::SQLITE_DESERIALIZE_RESIZEABLE;
        let rc = rusqlite::ffi::sqlite3_deserialize(
            conn.handle(),
            c"main".as_ptr(),
            buf,
            len_i64,
            len_i64,
            flags,
        );
        if rc != rusqlite::ffi::SQLITE_OK {
            rusqlite::ffi::sqlite3_free(buf.cast());
            return Err(DbError::Migration(format!(
                "sqlite3_deserialize failed with rc={rc}"
            )));
        }
    }
    conn.pragma_update(None, "foreign_keys", "ON")?;
    Ok(Some(schema::MIGRATIONS.len()))
}

/// Alexandria's mark in the SQLite file header. A database carrying any other
/// value was written by something else, and that is knowable before reading a
/// table.
///
/// Derived from the family name rather than a four-letter abbreviation, since
/// the header field holds 32 bits and `alexandria` does not fit in four
/// characters. Reproduce with:
///
/// ```text
/// python3 -c "import hashlib; \
///   print(int.from_bytes(hashlib.sha256(b'alexandria.profile').digest()[:4], 'big') & 0x7FFFFFFF)"
/// ```
pub const SCHEMA_APPLICATION_ID: i32 = 162_114_141;

/// Epoch of the current schema family. A new baseline bumps this; ordinary
/// migrations never do, because they extend a family rather than replace it.
pub const SCHEMA_EPOCH: i32 = 1;

/// Family name carried in `_schema_identity`, so a refusal can say which
/// family a file belongs to rather than only that it is wrong.
pub const SCHEMA_FAMILY: &str = "alexandria.profile";

/// Create the applied-migration ledger. Shared so the app and the CLI cannot
/// drift apart on the DDL for the one table both of them read.
pub fn ensure_migration_table(conn: &Connection) -> Result<(), DbError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS _migrations (
                version  INTEGER PRIMARY KEY,
                name     TEXT NOT NULL,
                applied_at TEXT NOT NULL DEFAULT (datetime('now'))
            );",
    )?;
    Ok(())
}

fn pragma_i32(conn: &Connection, name: &str) -> Result<i32, DbError> {
    Ok(conn.query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))?)
}

/// Tables that belong to a schema rather than to this bookkeeping.
fn has_user_tables(conn: &Connection) -> Result<bool, DbError> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' \
         AND name NOT LIKE 'sqlite_%' AND name NOT IN ('_migrations', '_schema_identity')",
        [],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

fn recorded_migrations(conn: &Connection) -> Result<i64, DbError> {
    let exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = '_migrations'",
        [],
        |row| row.get(0),
    )?;
    if exists == 0 {
        return Ok(0);
    }
    Ok(conn.query_row("SELECT COUNT(*) FROM _migrations", [], |row| row.get(0))?)
}

fn unsupported(message: String) -> DbError {
    DbError::UnsupportedSchema(format!(
        "{message}. Move or remove the file and Alexandria will create a fresh \
         profile, or open it with the build that wrote it. Nothing has been \
         changed or deleted."
    ))
}

/// Establish that this file belongs to this schema family, or refuse it.
///
/// A fresh file is stamped; a file already carrying the stamp is checked; and
/// anything else is refused without a single write. The stamp lives in the
/// SQLite header rather than only in a table, so a database whose contents are
/// unrecognisable can still be identified, and a foreign file cannot be
/// mistaken for ours by having been migrated to the same version number.
fn validate_or_stamp_identity(conn: &Connection) -> Result<(), DbError> {
    let application_id = pragma_i32(conn, "application_id")?;
    let epoch = pragma_i32(conn, "user_version")?;

    if application_id == 0 && epoch == 0 {
        if has_user_tables(conn)? || recorded_migrations(conn)? > 0 {
            return Err(unsupported(
                "this file holds a schema from an earlier Alexandria that predates \
                 schema-family identity, and it is not upgraded to the current baseline"
                    .into(),
            ));
        }
        conn.pragma_update(None, "application_id", SCHEMA_APPLICATION_ID)?;
        conn.pragma_update(None, "user_version", SCHEMA_EPOCH)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS _schema_identity (
                 family     TEXT PRIMARY KEY,
                 epoch      INTEGER NOT NULL,
                 created_at TEXT NOT NULL DEFAULT (datetime('now'))
             );",
        )?;
        conn.execute(
            "INSERT OR IGNORE INTO _schema_identity (family, epoch) VALUES (?1, ?2)",
            rusqlite::params![SCHEMA_FAMILY, SCHEMA_EPOCH],
        )?;
        return Ok(());
    }

    if application_id != SCHEMA_APPLICATION_ID {
        return Err(unsupported(format!(
            "this file is not an Alexandria profile database (application id {application_id:#010x})"
        )));
    }
    if epoch > SCHEMA_EPOCH {
        return Err(unsupported(format!(
            "this profile was written by a newer Alexandria (schema epoch {epoch}, \
             this build understands {SCHEMA_EPOCH})"
        )));
    }
    if epoch < SCHEMA_EPOCH {
        return Err(unsupported(format!(
            "this profile belongs to an earlier schema family (epoch {epoch}, \
             this build requires {SCHEMA_EPOCH})"
        )));
    }

    // The header says it is ours; the contents must agree.
    let recorded: Option<(String, i32)> = conn
        .query_row(
            "SELECT family, epoch FROM _schema_identity LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    match recorded {
        Some((family, recorded_epoch)) if family == SCHEMA_FAMILY && recorded_epoch == epoch => {
            Ok(())
        }
        Some((family, recorded_epoch)) => Err(unsupported(format!(
            "this profile's header and contents disagree: the header says \
             {SCHEMA_FAMILY} epoch {epoch}, the database says {family} epoch {recorded_epoch}"
        ))),
        None => Err(unsupported(
            "this profile carries the Alexandria header but no schema identity".into(),
        )),
    }
}

fn run_migrations_from_connection(
    conn: &Connection,
    migrations: &[(i64, &str, &str)],
) -> Result<usize, DbError> {
    // Identity first: a file from another family is refused before it is read
    // or written, so neither entry point can act on a database it does not
    // understand.
    validate_or_stamp_identity(conn)?;
    ensure_migration_table(conn)?;
    let mut migrated = reconcile_provisional_notifications(conn, migrations)?;

    let mut applied = migration_history(conn)?;
    if prefix_len(&applied, migrations) != applied.len() {
        migrated += reconcile_polish_preview(conn, migrations)?;
        applied = migration_history(conn)?;
    }

    for (version, name, sql) in migrations.iter().skip(applied.len()) {
        // Migrations that rebuild a parent table run with foreign keys off,
        // so its children keep their rows; they are checked before commit.
        let rebuilt_children: &[&str] = match (*version, *name) {
            (79, "irl_delivery") => &["irl_attempts"],
            (96, "application_guardian_approval") => &[
                "application_tokens",
                "application_shares",
                "hiring_messages",
                "interview_feedback",
                "application_rounds",
                "no_show_reports",
                "guardian_approval_deliveries",
                "record_destination_requests",
                "org_grant_requests",
            ],
            _ => &[],
        };
        let foreign_keys = !rebuilt_children.is_empty() && pragma_i32(conn, "foreign_keys")? != 0;
        if foreign_keys {
            conn.pragma_update(None, "foreign_keys", false)?;
        }
        let apply = || -> Result<bool, DbError> {
            let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
            // Another connection may have migrated while this one waited for
            // the writer lock. Recheck under that lock before executing SQL.
            let recorded_name: Option<String> = tx
                .query_row(
                    "SELECT name FROM _migrations WHERE version = ?1",
                    [version],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(recorded_name) = recorded_name {
                if recorded_name != *name {
                    return Err(DbError::Migration(format!(
                        "migration {version} has unexpected name {recorded_name}"
                    )));
                }
                tx.commit()?;
                return Ok(false);
            }
            log::info!("Running migration {}: {}", version, name);
            apply_profile_migration(&tx, *version, name, sql).map_err(|e| {
                DbError::Migration(format!("migration {} ({}) failed: {}", version, name, e))
            })?;
            tx.execute(
                "INSERT INTO _migrations (version, name) VALUES (?1, ?2)",
                rusqlite::params![version, name],
            )?;
            for child in rebuilt_children {
                if tx
                    .prepare(&format!("PRAGMA foreign_key_check({child})"))?
                    .exists([])?
                {
                    return Err(DbError::Migration(format!("invalid reference in {child}")));
                }
            }
            tx.commit()?;
            Ok(true)
        };
        let result = apply();
        if foreign_keys {
            conn.pragma_update(None, "foreign_keys", true)?;
        }
        migrated += usize::from(result?);
    }

    Ok(migrated)
}

// The signed-status-list preview shipped this table in the baseline before
// the same change was assigned migration 56. Preserve its ownership flags
// and signed documents only when the stored DDL matches that exact build.
const PREVIEW_STATUS_LISTS: &str = include_str!("preview_status_lists.sql");

fn apply_profile_migration(
    tx: &Transaction<'_>,
    version: i64,
    name: &str,
    sql: &str,
) -> rusqlite::Result<()> {
    if (version, name) == (56, "status_list_documents") {
        // Migrations 12 and 42 appended columns to the original CREATE.
        let original = PREVIEW_STATUS_LISTS.trim_end().trim_end_matches(");");
        let archived = format!(
            "{original}, published_version INTEGER NOT NULL DEFAULT 0, valid_from INTEGER)"
        );
        let preview: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table'
             AND name='credential_status_lists' AND sql=?1)",
            [archived],
            |row| row.get(0),
        )?;
        if preview {
            return Ok(());
        }
    }
    tx.execute_batch(sql)
}

fn migration_history(conn: &Connection) -> Result<Vec<(i64, String)>, DbError> {
    let mut stmt = conn.prepare("SELECT version, name FROM _migrations ORDER BY version")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn prefix_len(history: &[(i64, String)], migrations: &[(i64, &str, &str)]) -> usize {
    history
        .iter()
        .zip(migrations)
        .take_while(|((version, name), (expected, label, _))| version == expected && name == label)
        .count()
}

// Each pair maps a recorded version to the version with the same SQL on the
// combined branch. Only these preview histories follow the common 55 entries.
const POLISH_PREVIEWS: &[&[(i64, i64)]] = &[
    &[(56, 57)],
    &[(56, 57), (57, 58)],
    &[(56, 58)],
    &[(62, 62)],
    &[(56, 56), (58, 58)],
    &[(56, 56), (59, 59)],
    &[(56, 56), (59, 59), (63, 63)],
    &[(56, 56), (59, 59), (63, 63), (66, 66)],
    &[(56, 56), (57, 57), (60, 60)],
    &[(56, 56), (57, 57), (60, 60), (67, 67)],
    &[(56, 56), (62, 62)],
    &[(56, 56), (61, 61)],
    &[(56, 56), (61, 61), (62, 62)],
    &[(56, 56), (61, 61), (64, 64)],
    &[(56, 56), (61, 61), (62, 62), (64, 64)],
    &[(56, 56), (61, 61), (62, 62), (64, 64), (65, 65)],
    &[(56, 56), (58, 58), (61, 61), (62, 62), (64, 64), (65, 65)],
    &[
        (56, 56),
        (58, 58),
        (59, 59),
        (61, 61),
        (62, 62),
        (63, 63),
        (64, 64),
        (65, 65),
    ],
];

fn reconcile_polish_preview(
    conn: &Connection,
    migrations: &[(i64, &str, &str)],
) -> Result<usize, DbError> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let history = migration_history(&tx)?;
    let prefix = prefix_len(&history, migrations);
    let Some((version, name)) = history.get(prefix) else {
        return Ok(0);
    };
    let unsupported = || {
        DbError::Migration(format!("migration history is not a supported prefix or known preview at version {version} ({name}). Use a compatible application to open this profile."))
    };
    if migrations.get(55).map(|m| (m.0, m.1)) != Some((56, "status_list_documents"))
        || history.len() <= 55
        || prefix < 55
    {
        return Err(unsupported());
    }
    let tail = &history[55..];
    let known = POLISH_PREVIEWS.iter().copied().find(|preview| {
        preview.len() == tail.len()
            && preview
                .iter()
                .zip(tail)
                .all(|(&(old, canonical), (v, name))| {
                    old == *v
                        && migrations
                            .get((canonical - 1) as usize)
                            .is_some_and(|m| m.0 == canonical && m.1 == name)
                })
    });
    let preview = known.ok_or_else(unsupported)?;
    // Move higher versions first to preserve every marker and its original date.
    for &(old, new) in preview.iter().rev().filter(|(old, new)| old != new) {
        tx.execute(
            "UPDATE _migrations SET version=?2 WHERE version=?1",
            [old, new],
        )?;
    }
    if preview.contains(&(62, 62)) {
        // The original one-line migration added the column but left existing
        // titles as placeholders. Its stored DDL distinguishes it from the
        // later version even when the two builds have the same migration IDs.
        tx.execute(
            "UPDATE chat_threads SET title_origin='typed'
             WHERE title<>'' AND title_origin='placeholder'
             AND EXISTS(SELECT 1 FROM sqlite_schema WHERE name='chat_threads' AND instr(sql,?1)>0)",
            ["title_origin TEXT NOT NULL DEFAULT 'placeholder' CHECK (title_origin IN ('placeholder', 'automatic', 'typed'))"],
        )?;
    }
    let last = preview.last().ok_or_else(unsupported)?.1;
    let mut count = 0;
    for &(v, name, sql) in migrations.iter().skip(55).take_while(|m| m.0 <= last) {
        if !preview.iter().any(|(_, done)| *done == v) {
            apply_profile_migration(&tx, v, name, sql)?;
            tx.execute(
                "INSERT INTO _migrations(version,name) VALUES (?1,?2)",
                rusqlite::params![v, name],
            )?;
            count += 1;
        }
    }
    tx.commit()?;
    Ok(count)
}

/// The development notification branch used version 18 before main assigned
/// it to call kinds. Bridge only that exact history, keeping its tables and
/// original timestamp. Moving the marker and applying main's intervening
/// migrations are one transaction: a failed upgrade must remain retryable as
/// the original provisional database, never as a history with a gap.
fn reconcile_provisional_notifications(
    conn: &Connection,
    migrations: &[(i64, &str, &str)],
) -> Result<usize, DbError> {
    if !matches!(migrations.get(17), Some((18, "call_kinds", _)))
        || !matches!(migrations.get(27), Some((28, "notifications", _)))
    {
        return Ok(0);
    }
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let history = {
        let mut stmt = tx.prepare("SELECT version, name FROM _migrations ORDER BY version")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    if !history
        .iter()
        .any(|(v, n)| *v == 18 && n == "notifications")
    {
        return Ok(0);
    }
    if history.len() != 18
        || history[..17]
            .iter()
            .zip(migrations)
            .any(|((v, n), (expected_v, expected_n, _))| v != expected_v || n != expected_n)
    {
        return Err(DbError::Migration(
            "unsupported provisional notification history; database left unchanged".into(),
        ));
    }
    // A provisional marker alone is insufficient to adopt the notification
    // schema. Refuse missing/incomplete storage instead of marking it current
    // and hiding the damage behind a successful upgrade.
    for query in [
        "SELECT id, kind, title, body, route, source, dedupe_key, payload_json, created_at, read_at FROM notifications LIMIT 0",
        "SELECT dedupe_key, seen_at FROM notification_dedupe LIMIT 0",
        "SELECT cloud_origin, device_id, platform, token, registered_at FROM push_registrations LIMIT 0",
    ] {
        tx.prepare(query).map_err(|e| {
            DbError::Migration(format!("incomplete provisional notification schema: {e}"))
        })?;
    }
    tx.execute(
        "UPDATE _migrations SET version = 28 WHERE version = 18 AND name = 'notifications'",
        [],
    )?;
    for (version, name, sql) in &migrations[17..27] {
        tx.execute_batch(sql)
            .map_err(|e| DbError::Migration(format!("migration {version} ({name}) failed: {e}")))?;
        tx.execute(
            "INSERT INTO _migrations (version, name) VALUES (?1, ?2)",
            rusqlite::params![version, name],
        )?;
    }
    tx.commit()?;
    Ok(10)
}

/// Join a caller-owned transaction, or own one until the complete derived-state
/// operation succeeds. Never commit a transaction opened by the caller.
pub(crate) fn with_transaction<T>(
    conn: &Connection,
    operation: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    transaction_with(conn, operation, |e| e.to_string())
}

/// [`with_transaction`] for an operation with a typed error.
pub(crate) fn with_typed_transaction<T, E: From<rusqlite::Error>>(
    conn: &Connection,
    operation: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    transaction_with(conn, operation, E::from)
}

fn transaction_with<T, E>(
    conn: &Connection,
    operation: impl FnOnce() -> Result<T, E>,
    db_error: impl Fn(rusqlite::Error) -> E,
) -> Result<T, E> {
    let tx = if conn.is_autocommit() {
        Some(conn.unchecked_transaction().map_err(&db_error)?)
    } else {
        None
    };
    let result = operation()?;
    if let Some(tx) = tx {
        tx.commit().map_err(&db_error)?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_migration_rolls_back_schema_and_data_before_retry() {
        let db = Database::open_in_memory().unwrap();
        let first = (1, "initial", "CREATE TABLE items (id INTEGER PRIMARY KEY);");
        let broken = (
            2,
            "extend",
            "ALTER TABLE items ADD COLUMN label TEXT; \
             INSERT INTO items (id, label) VALUES (1, 'kept only on success'); \
             INSERT INTO missing_table VALUES (1);",
        );
        assert!(db.run_migrations_from(&[first, broken]).is_err());
        assert!(db.conn.is_autocommit());
        assert!(db.conn.prepare("SELECT label FROM items").is_err());
        assert_eq!(
            db.conn
                .query_row("SELECT COUNT(*) FROM items", [], |row| row.get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(
            db.conn
                .query_row("SELECT MAX(version) FROM _migrations", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            1
        );
        let repaired = (2, "extend", "ALTER TABLE items ADD COLUMN label TEXT;");
        db.run_migrations_from(&[first, repaired]).unwrap();
        db.run_migrations_from(&[first, repaired]).unwrap();
        assert!(db.conn.prepare("SELECT label FROM items").is_ok());
    }

    #[test]
    fn migration_marker_failure_rolls_back_the_schema() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations_from(&[]).unwrap();
        db.conn
            .execute_batch(
                "CREATE TRIGGER reject_marker BEFORE INSERT ON _migrations \
             BEGIN SELECT RAISE(ABORT, 'injected marker failure'); END;",
            )
            .unwrap();
        let migrations = [(1, "first", "CREATE TABLE new_table (id INTEGER);")];
        assert!(db.run_migrations_from(&migrations).is_err());
        assert!(db.conn.prepare("SELECT * FROM new_table").is_err());
        db.conn.execute_batch("DROP TRIGGER reject_marker").unwrap();
        db.run_migrations_from(&migrations).unwrap();
    }

    #[test]
    fn migration_history_gaps_unknown_versions_and_renames_are_rejected() {
        for history in [
            "INSERT INTO _migrations (version, name) VALUES (2, 'second')",
            "INSERT INTO _migrations (version, name) VALUES (99, 'future')",
            "INSERT INTO _migrations (version, name) VALUES (1, 'unexpected')",
        ] {
            let db = Database::open_in_memory().unwrap();
            db.run_migrations_from(&[]).unwrap();
            db.conn.execute(history, []).unwrap();
            assert!(matches!(
                db.run_migrations_from(&[(1, "first", "CREATE TABLE untouched (id INTEGER);")]),
                Err(DbError::Migration(_))
            ));
            assert!(db.conn.prepare("SELECT * FROM untouched").is_err());
        }
    }

    #[test]
    fn known_preview_profiles_upgrade_atomically_and_preserve_their_data() {
        let migrations = schema::MIGRATIONS;
        for preview in POLISH_PREVIEWS {
            if preview
                .iter()
                .any(|(_, v)| *v > migrations.last().unwrap().0)
            {
                continue;
            }
            let db = Database::open_in_memory().unwrap();
            let mut old = migrations[..55].to_vec();
            for &(recorded, canonical) in *preview {
                let (_, name, sql) = migrations[(canonical - 1) as usize];
                old.push((recorded, name, sql));
            }
            db.run_migrations_from(&old).unwrap();
            db.conn.execute("INSERT INTO courses(id,title,author_address) VALUES ('kept','My course','local')", []).unwrap();
            db.run_migrations().unwrap();
            assert_eq!(
                migration_history(db.conn()).unwrap().len(),
                migrations.len()
            );
            assert_eq!(run_migrations_on_connection(db.conn()).unwrap(), 0);
            assert_eq!(
                db.conn
                    .query_row("SELECT title FROM courses WHERE id='kept'", [], |r| r
                        .get::<_, String>(0))
                    .unwrap(),
                "My course"
            );
        }
        let db = Database::open_in_memory().unwrap();
        let mut old = migrations[..56].to_vec();
        old.push(migrations[58]);
        db.run_migrations_from(&old).unwrap();
        let before = migration_history(db.conn()).unwrap();
        db.conn.execute_batch("CREATE TRIGGER reject_insert BEFORE INSERT ON _migrations BEGIN SELECT RAISE(ABORT,'fixture'); END").unwrap();
        assert!(db.run_migrations().is_err());
        assert_eq!(migration_history(db.conn()).unwrap(), before);
        db.conn.execute_batch("DROP TRIGGER reject_insert").unwrap();
        db.run_migrations().unwrap();
    }

    #[test]
    fn title_upgrade_distinguishes_two_previews_with_the_same_ledger() {
        let migrations = schema::MIGRATIONS;
        for (sql, expected) in [
            ("ALTER TABLE chat_threads ADD COLUMN title_origin TEXT NOT NULL DEFAULT 'placeholder' CHECK (title_origin IN ('placeholder', 'automatic', 'typed'));", "typed"),
            (migrations[61].2, "placeholder"),
        ] {
            let db = Database::open_in_memory().unwrap();
            let mut old = migrations[..56].to_vec();
            old.push(migrations[60]);
            old.push((62, "chat_title_origin", sql));
            db.run_migrations_from(&old).unwrap();
            db.conn.execute("INSERT INTO chat_threads(id,title,created_at,updated_at) VALUES ('kept','Saved name','2026-01-01','2026-01-01')", []).unwrap();
            db.run_migrations().unwrap();
            let origin: String = db.conn.query_row(
                "SELECT title_origin FROM chat_threads WHERE id='kept' AND title='Saved name'",
                [], |row| row.get(0),
            ).unwrap();
            assert_eq!(origin, expected);
        }
    }

    #[test]
    fn published_inline_status_lists_survive_both_preview_histories() {
        let migrations = schema::MIGRATIONS;
        let baseline = migrations[0].2;
        let start = baseline
            .find("CREATE TABLE credential_status_lists (")
            .unwrap();
        let end = start + baseline[start..].find("\n);").unwrap() + 3;
        let mut inline_baseline = baseline.to_owned();
        inline_baseline.replace_range(start..end, PREVIEW_STATUS_LISTS.trim_end());

        for with_scorecard in [false, true] {
            let db = Database::open_in_memory().unwrap();
            let mut old = migrations[..55].to_vec();
            old[0].2 = &inline_baseline;
            if with_scorecard {
                let (_, name, sql) = migrations[56];
                old.push((56, name, sql));
            }
            db.run_migrations_from(&old).unwrap();
            db.conn.execute_batch(
                "INSERT INTO credential_status_lists(list_id,issuer_did,bits,document,issued_here)
                 VALUES ('local','issuer',X'00','signed-local',1),('received','peer',X'01','signed-peer',0)"
            ).unwrap();
            db.run_migrations().unwrap();
            let preserved: i64 = db
                .conn
                .query_row(
                    "SELECT COUNT(*) FROM credential_status_lists
                 WHERE (list_id='local' AND document='signed-local' AND issued_here=1)
                    OR (list_id='received' AND document='signed-peer' AND issued_here=0)",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(preserved, 2);
            assert_eq!(run_migrations_on_connection(db.conn()).unwrap(), 0);
        }
    }

    #[test]
    fn encrypted_database_reopens_after_failed_upgrade_without_partial_schema() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("migration-test.db");
        let key = [42; 32];
        let first = (1, "initial", "CREATE TABLE saved (id INTEGER PRIMARY KEY);");
        {
            let db = Database::open_encrypted(&path, &key).unwrap();
            db.run_migrations_from(&[first]).unwrap();
            db.conn.execute("INSERT INTO saved VALUES (7)", []).unwrap();
            assert!(db
                .run_migrations_from(&[
                    first,
                    (
                        2,
                        "extend",
                        "ALTER TABLE saved ADD COLUMN label TEXT; INSERT INTO absent VALUES (1);"
                    )
                ])
                .is_err());
        }
        assert!(!Database::is_plaintext(&path));
        let db = Database::open_encrypted(&path, &key).unwrap();
        assert!(db.conn.prepare("SELECT label FROM saved").is_err());
        db.run_migrations_from(&[
            first,
            (2, "extend", "ALTER TABLE saved ADD COLUMN label TEXT;"),
        ])
        .unwrap();
        assert_eq!(
            db.conn
                .query_row("SELECT id FROM saved", [], |row| row.get::<_, i64>(0))
                .unwrap(),
            7
        );
    }

    #[test]
    fn open_in_memory_and_migrate() {
        let db = Database::open_in_memory().expect("failed to open in-memory db");
        db.run_migrations().expect("migrations failed");

        // Verify tables exist by querying sqlite_master
        let table_count: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE '\\__%' ESCAPE '\\'",
                [],
                |row| row.get(0),
            )
            .expect("failed to query tables");

        // We should have at least the core tables (courses, enrollments, skills, etc.)
        assert!(
            table_count >= 10,
            "expected at least 10 tables after migration, got {}",
            table_count
        );
    }

    #[test]
    fn migrations_are_idempotent() {
        let db = Database::open_in_memory().expect("failed to open in-memory db");
        db.run_migrations().expect("first migration failed");
        db.run_migrations()
            .expect("second migration should be idempotent");
    }
}

pub mod discussions;
