//! Ordered SQL migration runner.
//!
//! Migrations are embedded SQL files tracked in
//! `schema_migrations(version INTEGER PRIMARY KEY, name TEXT NOT NULL,
//! applied_at TEXT NOT NULL)`. Each pending migration runs together with its
//! tracking insert inside one transaction, so a failure leaves no partial
//! schema and no version row.
//!
//! [`MIGRATIONS`] is intentionally empty in this task. S0-04 appends
//! `0001_initial.sql` (embedded with `include_str!`) to the slice.

use std::collections::HashSet;

use chrono::{SecondsFormat, Utc};
use rusqlite::{Connection, params};

use crate::storage::{DbHandle, StorageError};

/// One embedded migration in strict version order.
#[derive(Debug, Clone, Copy)]
pub struct Migration {
    /// Monotonically increasing version number, starting at 1.
    pub version: i64,
    /// Stable human-readable name recorded alongside the version.
    pub name: &'static str,
    /// SQL executed as one batch inside the migration transaction.
    pub sql: &'static str,
}

/// Static migration list.
pub static MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "initial_schema",
    sql: include_str!("migrations/0001_initial.sql"),
}];

const CREATE_SCHEMA_MIGRATIONS: &str = "CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    applied_at TEXT NOT NULL
);";

/// Creates the `schema_migrations` tracking table when it does not exist.
pub fn ensure_migrations_table(conn: &Connection) -> Result<(), StorageError> {
    conn.execute_batch(CREATE_SCHEMA_MIGRATIONS)?;
    Ok(())
}

/// Returns applied versions in ascending order.
pub fn applied_versions(conn: &Connection) -> Result<Vec<i64>, StorageError> {
    let mut stmt = conn.prepare("SELECT version FROM schema_migrations ORDER BY version ASC")?;
    let versions = stmt
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    Ok(versions)
}

/// Applies every pending migration from `migrations`.
///
/// The slice must be strictly ascending and unique. Already-applied versions
/// are skipped, making repeated runs idempotent. Returns the versions applied
/// by this call.
pub fn apply_migrations(
    conn: &mut Connection,
    migrations: &[Migration],
) -> Result<Vec<i64>, StorageError> {
    validate_migration_order(migrations)?;
    ensure_migrations_table(conn)?;

    let already_applied: HashSet<i64> = applied_versions(conn)?.into_iter().collect();
    let mut newly_applied = Vec::new();

    for migration in migrations {
        if already_applied.contains(&migration.version) {
            continue;
        }

        let tx = conn.transaction()?;
        tx.execute_batch(migration.sql)
            .map_err(|source| migration_failed(migration, source))?;
        tx.execute(
            "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
            params![
                migration.version,
                migration.name,
                Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
            ],
        )
        .map_err(|source| migration_failed(migration, source))?;
        tx.commit()
            .map_err(|source| migration_failed(migration, source))?;

        newly_applied.push(migration.version);
    }

    Ok(newly_applied)
}

/// Applies the static [`MIGRATIONS`] list to `db` using the blocking helper.
///
/// Intended for startup paths that run before the async runtime is serving
/// requests.
pub fn migrate(db: &DbHandle) -> Result<Vec<i64>, StorageError> {
    db.with_connection(|conn| apply_migrations(conn, MIGRATIONS))
}

fn validate_migration_order(migrations: &[Migration]) -> Result<(), StorageError> {
    for pair in migrations.windows(2) {
        if pair[1].version <= pair[0].version {
            return Err(StorageError::InvalidMigrationSet(format!(
                "versions must be strictly ascending and unique, got {} followed by {}",
                pair[0].version, pair[1].version
            )));
        }
    }
    Ok(())
}

fn migration_failed(migration: &Migration, source: rusqlite::Error) -> StorageError {
    StorageError::MigrationFailed {
        version: migration.version,
        name: migration.name,
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_MIGRATIONS: &[Migration] = &[
        Migration {
            version: 1,
            name: "create_widgets",
            sql: "CREATE TABLE widgets (id INTEGER PRIMARY KEY, name TEXT NOT NULL);",
        },
        Migration {
            version: 2,
            name: "add_widget_note",
            sql: "ALTER TABLE widgets ADD COLUMN note TEXT;",
        },
    ];

    fn memory_connection() -> Connection {
        Connection::open_in_memory().unwrap()
    }

    fn table_exists(conn: &Connection, name: &str) -> bool {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [name],
                |row| row.get(0),
            )
            .unwrap();
        count == 1
    }

    #[test]
    fn creates_schema_migrations_and_applies_injected_migrations() {
        let mut conn = memory_connection();

        let applied = apply_migrations(&mut conn, TEST_MIGRATIONS).unwrap();

        assert_eq!(applied, vec![1, 2]);
        assert!(table_exists(&conn, "schema_migrations"));
        assert!(table_exists(&conn, "widgets"));
        assert_eq!(applied_versions(&conn).unwrap(), vec![1, 2]);

        let recorded_name: String = conn
            .query_row(
                "SELECT name FROM schema_migrations WHERE version = 2",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(recorded_name, "add_widget_note");
    }

    #[test]
    fn second_run_is_idempotent() {
        let mut conn = memory_connection();

        assert_eq!(
            apply_migrations(&mut conn, TEST_MIGRATIONS).unwrap(),
            vec![1, 2]
        );
        assert!(
            apply_migrations(&mut conn, TEST_MIGRATIONS)
                .unwrap()
                .is_empty()
        );
        assert_eq!(applied_versions(&conn).unwrap(), vec![1, 2]);

        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(rows, 2);
    }

    #[test]
    fn rejects_duplicate_versions() {
        let mut conn = memory_connection();
        let duplicate = [
            Migration {
                version: 1,
                name: "first",
                sql: "CREATE TABLE first_table (id INTEGER);",
            },
            Migration {
                version: 1,
                name: "duplicate",
                sql: "CREATE TABLE duplicate_table (id INTEGER);",
            },
        ];

        let result = apply_migrations(&mut conn, &duplicate);

        assert!(matches!(result, Err(StorageError::InvalidMigrationSet(_))));
        assert!(!table_exists(&conn, "first_table"));
        assert!(!table_exists(&conn, "duplicate_table"));
    }

    #[test]
    fn rejects_descending_versions() {
        let mut conn = memory_connection();
        let descending = [
            Migration {
                version: 2,
                name: "second",
                sql: "CREATE TABLE second_table (id INTEGER);",
            },
            Migration {
                version: 1,
                name: "first",
                sql: "CREATE TABLE first_table (id INTEGER);",
            },
        ];

        let result = apply_migrations(&mut conn, &descending);

        assert!(matches!(result, Err(StorageError::InvalidMigrationSet(_))));
        assert!(!table_exists(&conn, "second_table"));
        assert!(!table_exists(&conn, "first_table"));
    }

    #[test]
    fn failing_migration_rolls_back_schema_and_version_row() {
        let mut conn = memory_connection();
        let failing: &[Migration] = &[Migration {
            version: 1,
            name: "broken",
            sql: "CREATE TABLE broken (id INTEGER); THIS IS NOT VALID SQL;",
        }];

        let result = apply_migrations(&mut conn, failing);

        assert!(matches!(
            result,
            Err(StorageError::MigrationFailed { version: 1, .. })
        ));
        assert!(table_exists(&conn, "schema_migrations"));
        assert!(!table_exists(&conn, "broken"));
        assert!(applied_versions(&conn).unwrap().is_empty());
    }

    #[test]
    fn only_pending_migrations_run() {
        let mut conn = memory_connection();
        let first = &TEST_MIGRATIONS[..1];
        assert_eq!(apply_migrations(&mut conn, first).unwrap(), vec![1]);

        assert_eq!(
            apply_migrations(&mut conn, TEST_MIGRATIONS).unwrap(),
            vec![2]
        );
        assert_eq!(applied_versions(&conn).unwrap(), vec![1, 2]);
    }

    #[test]
    fn migrate_creates_tracking_table_with_static_list() {
        let db = DbHandle::open_in_memory().unwrap();

        let applied = migrate(&db).unwrap();

        assert_eq!(applied, vec![1]);
        assert!(migrate(&db).unwrap().is_empty());
        let exists: i64 = db
            .with_connection(|conn| {
                conn.query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap();
        assert_eq!(exists, 1);
    }
}
