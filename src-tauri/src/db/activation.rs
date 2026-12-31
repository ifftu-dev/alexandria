//! Whether the open profile is in use or waits for its guardian, kept in
//! memory so that admitting a command does not wait for the database.
//!
//! The value belongs to one [`Database`](super::Database), so to one unlock
//! of one profile. No writer publishes it: a temporary trigger on
//! `local_identity` forgets it whenever the column is written, by any
//! statement on the connection. The executor reads it again at the end of
//! that job, after the change is committed or rolled back and before the
//! database is released; anything else that finds it forgotten reads it once.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;

use rusqlite::functions::FunctionFlags;
use rusqlite::Connection;

/// Nothing tells of changes, so the value is never kept.
const UNWATCHED: u8 = 0;
const FORGOTTEN: u8 = 1;
const WAITING: u8 = 2;
const ACTIVE: u8 = 3;

#[derive(Debug, Clone)]
pub(crate) struct Activation(Arc<AtomicU8>);

impl Default for Activation {
    fn default() -> Self {
        Self(Arc::new(AtomicU8::new(UNWATCHED)))
    }
}

impl Activation {
    /// Whether the profile is in use, when that is known.
    pub(crate) fn known(&self) -> Option<bool> {
        match self.0.load(Ordering::Acquire) {
            ACTIVE => Some(true),
            WAITING => Some(false),
            _ => None,
        }
    }

    pub(super) fn forgotten(&self) -> bool {
        self.0.load(Ordering::Acquire) == FORGOTTEN
    }

    /// Keeps what was just read from a watched connection. The caller holds
    /// that connection, so nothing can have changed it since.
    pub(super) fn keep(&self, active: bool) {
        let value = if active { ACTIVE } else { WAITING };
        let _ = self
            .0
            .compare_exchange(FORGOTTEN, value, Ordering::AcqRel, Ordering::Acquire);
    }

    /// Forgets the value whenever `conn` writes the column from now on.
    pub(super) fn watch(&self, conn: &Connection) -> rusqlite::Result<()> {
        let value = self.0.clone();
        conn.create_scalar_function(
            "profile_activation_written",
            0,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_INNOCUOUS,
            move |_| {
                value.store(FORGOTTEN, Ordering::Release);
                Ok(rusqlite::types::Null)
            },
        )?;
        conn.execute_batch(
            "CREATE TEMP TRIGGER IF NOT EXISTS profile_activation_updated \
                 AFTER UPDATE OF activation_state ON main.local_identity \
                 BEGIN SELECT profile_activation_written(); END;
             CREATE TEMP TRIGGER IF NOT EXISTS profile_activation_inserted \
                 AFTER INSERT ON main.local_identity \
                 BEGIN SELECT profile_activation_written(); END;
             CREATE TEMP TRIGGER IF NOT EXISTS profile_activation_deleted \
                 AFTER DELETE ON main.local_identity \
                 BEGIN SELECT profile_activation_written(); END;",
        )?;
        self.0.store(FORGOTTEN, Ordering::Release);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::db::Database;

    #[test]
    fn every_way_of_writing_the_state_is_noticed() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let activation = db.activation();
        assert!(db.read_activation().is_err());
        for (statement, active) in [
            (
                "INSERT INTO local_identity (id, stake_address, payment_address, activation_state) \
                 VALUES (1, 's', 'p', 'pending_guardian')",
                Some(false),
            ),
            ("UPDATE local_identity SET activation_state = 'active'", Some(true)),
            (
                "INSERT OR REPLACE INTO local_identity (id, stake_address, payment_address, activation_state) \
                 VALUES (1, 's', 'p', 'pending_guardian')",
                Some(false),
            ),
            (
                "UPDATE local_identity SET display_name = 'A', activation_state = 'active' WHERE id = 1",
                Some(true),
            ),
            ("DELETE FROM local_identity", None),
        ] {
            db.conn().execute(statement, []).unwrap();
            assert_eq!(activation.known(), None, "{statement}");
            assert_eq!(db.read_activation().ok(), active, "{statement}");
            assert_eq!(activation.known(), active, "{statement}");
        }
    }

    #[test]
    fn a_change_is_known_only_once_it_is_committed() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn()
            .execute(
                "INSERT INTO local_identity (id, stake_address, payment_address) VALUES (1, 's', 'p')",
                [],
            )
            .unwrap();
        assert!(db.read_activation().unwrap());
        db.conn()
            .execute_batch(
                "BEGIN; UPDATE local_identity SET activation_state = 'pending_guardian';",
            )
            .unwrap();
        assert!(!db.read_activation().unwrap());
        assert_eq!(db.activation().known(), None);
        db.conn().execute_batch("ROLLBACK").unwrap();
        assert!(db.read_activation().unwrap());
        assert_eq!(db.activation().known(), Some(true));
        // Other columns leave it known.
        db.conn()
            .execute("UPDATE local_identity SET display_name = 'A'", [])
            .unwrap();
        assert_eq!(db.activation().known(), Some(true));
    }
}
