uniffi::setup_scaffolding!();

mod categories;
mod error;
mod items;
mod shopping;
mod search;

use crate::error::CoreError;
use rusqlite::Connection;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

#[derive(uniffi::Object)]
pub struct ComprasCore {
    connection: Mutex<Connection>,
}

// Every method in this `uniffi::export` block becomes part of the ComprasCore public API.
// The `pub` keyword is ignored by `uniffi::export`.
#[uniffi::export]
impl ComprasCore {
    #[uniffi::constructor]
    pub fn init(db_path: String, language: String) -> Result<Arc<Self>, CoreError> {
        let mut conn = Connection::open(db_path)?;

        // SQLite has foreign keys disabled by default, and the setting is on a connection level.
        conn.execute("PRAGMA foreign_keys = ON;", [])?;

        Self::run_migrations(&mut conn, &language)?;

        Ok(Arc::new(Self {
            connection: Mutex::new(conn),
        }))
    }
}

impl ComprasCore {
    // If code panicked while holding it, the mutex is "poisoned" but the connection itself is fine,
    // so carry on with it.
    fn db(&self) -> MutexGuard<'_, Connection> {
        self.connection
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn run_migrations(conn: &mut Connection, language: &str) -> rusqlite::Result<()> {
        let current_migration_version: usize =
            conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;

        let migrations = [
            include_str!("../migrations/01_initial.sql"),
            include_str!("../migrations/02_default_categories.sql"),
        ];

        for (index, sql) in migrations
            .iter()
            .enumerate()
            .skip(current_migration_version)
        {
            let migration_version = index + 1;
            let tx = conn.transaction()?;

            if migration_version == 2 {
                // Migration 02_default_categories is a special case that needs the user's language
                tx.execute(
                    sql,
                    rusqlite::named_params! {":language": language, ":now": now()},
                )?;
            } else {
                tx.execute_batch(sql)?;
            }

            tx.pragma_update(None, "user_version", migration_version)?;
            tx.commit()?;
        }

        Ok(())
    }
}

/// SQLite has no date type, so we store them milliseconds since 1970 (UTC): easy to compare and sort.
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("The system clock is set before 1970")
        .as_millis() as i64
}

/// Normalize strings to be used for search and compare: single spaces, lowercase, no accents.
/// `nfd()` splits each letter into its base letter and accent marks which are then dropped.
fn normalize(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
        .nfd()
        .filter(|letter| !is_combining_mark(*letter))
        .collect()
}
