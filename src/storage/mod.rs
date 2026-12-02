//! Persistence layer built on SQLite.
//!
//! All direct SQL stays inside this module tree. Services and adapters must go
//! through repository functions instead of opening their own connections.
//!
//! # Concurrency model
//!
//! [`DbHandle`] owns exactly one writer connection behind a
//! [`parking_lot::Mutex`]. Async callers dispatch work through
//! [`tokio::task::spawn_blocking`], so multi-step transactions serialize with
//! zero `SQLITE_BUSY` lock contention and never block the async runtime.
//!
//! The single writer is the correctness boundary: every mutation that also
//! needs an external side effect (wake-up, WebSocket broadcast, worktree
//! action) must write its rows and outbox/stream rows inside one
//! [`DbHandle::transaction`] call.
//!
//! The optional read-only connection pool described in the design plan is
//! deliberately deferred. Until it exists, reads use the same writer
//! connection, which is correct under WAL even if less parallel.

#![allow(dead_code)] // Items land here before Stage 0 repositories consume them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use rusqlite::Connection;

pub mod media;
pub mod migrations;
pub mod repos;

const BUSY_TIMEOUT_MS: i64 = 5_000;
const SYNCHRONOUS_NORMAL: i64 = 1;

/// Errors returned by the persistence layer.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    /// A raw rusqlite failure that already carries enough context.
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    /// Filesystem failure while preparing the database location.
    #[error("io error at `{path}`: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    /// Opening the database file failed.
    #[error("failed to open database `{path}`: {source}")]
    Open {
        path: PathBuf,
        #[source]
        source: rusqlite::Error,
    },

    /// A pragma did not report the value required by the runtime contract.
    #[error("pragma verification failed: {0}")]
    Pragma(String),

    /// The supplied migration list is not strictly ascending and unique.
    #[error("invalid migration set: {0}")]
    InvalidMigrationSet(String),

    /// A migration's SQL or its tracking insert failed and was rolled back.
    #[error("migration {version} (`{name}`) failed: {source}")]
    MigrationFailed {
        version: i64,
        name: &'static str,
        #[source]
        source: rusqlite::Error,
    },

    /// The blocking thread running a database operation panicked or was
    /// cancelled.
    #[error("blocking database task failed to join: {0}")]
    Join(#[from] tokio::task::JoinError),
}

impl From<StorageError> for rusqlite::Error {
    fn from(err: StorageError) -> Self {
        match err {
            StorageError::Sqlite(e) => e,
            other => rusqlite::Error::ToSqlConversionFailure(Box::new(other)),
        }
    }
}

/// Clonable handle to the process-wide SQLite writer connection.
///
/// Cloning is cheap: every clone shares the same `Arc`-owned connection.
#[derive(Clone)]
pub struct DbHandle {
    inner: Arc<DbInner>,
}

struct DbInner {
    conn: Mutex<Connection>,
    path: Option<PathBuf>,
}

impl std::fmt::Debug for DbHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DbHandle")
            .field("path", &self.inner.path)
            .finish_non_exhaustive()
    }
}

impl DbHandle {
    /// Opens (or creates) the database at `path` and applies the runtime
    /// pragmas.
    ///
    /// Missing parent directories are created. File-backed databases run in
    /// WAL mode; see [`DbHandle::open_in_memory`] for tests.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        let path = path.as_ref().to_path_buf();

        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|source| StorageError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }

        let conn = Connection::open(&path).map_err(|source| StorageError::Open {
            path: path.clone(),
            source,
        })?;
        configure_connection(&conn, true)?;

        Ok(Self {
            inner: Arc::new(DbInner {
                conn: Mutex::new(conn),
                path: Some(path),
            }),
        })
    }

    /// Opens a private in-memory database for tests.
    ///
    /// WAL is skipped because it is meaningless for `:memory:`; the other
    /// pragmas are still applied and verified.
    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        configure_connection(&conn, false)?;

        Ok(Self {
            inner: Arc::new(DbInner {
                conn: Mutex::new(conn),
                path: None,
            }),
        })
    }

    /// Path of the backing database, or `None` for in-memory handles.
    pub fn path(&self) -> Option<&Path> {
        self.inner.path.as_deref()
    }

    /// Whether this handle targets a private in-memory database.
    pub fn is_in_memory(&self) -> bool {
        self.inner.path.is_none()
    }

    /// Runs a blocking read closure on the writer connection.
    ///
    /// The closure receives `&mut Connection` for API symmetry with
    /// [`DbHandle::write`], but must not mutate database state.
    pub async fn read<F, T>(&self, f: F) -> Result<T, StorageError>
    where
        F: FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
        T: Send + 'static,
    {
        self.run_blocking(f).await
    }

    /// Runs a blocking closure returning `Result<T, StorageError>` on the writer connection.
    pub async fn run<F, T>(&self, f: F) -> Result<T, StorageError>
    where
        F: FnOnce(&mut Connection) -> Result<T, StorageError> + Send + 'static,
        T: Send + 'static,
    {
        let inner = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || {
            let mut conn = inner.conn.lock();
            f(&mut conn)
        })
        .await
        .map_err(|e| StorageError::Io {
            path: PathBuf::from("<spawn_blocking>"),
            source: std::io::Error::other(e.to_string()),
        })?
    }

    /// Runs a blocking write closure on the writer connection.
    ///
    /// Multi-statement writes that must be atomic belong in
    /// [`DbHandle::transaction`] instead.
    pub async fn write<F, T>(&self, f: F) -> Result<T, StorageError>
    where
        F: FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
        T: Send + 'static,
    {
        self.run_blocking(f).await
    }

    /// Runs `f` inside a SQLite transaction, committing on `Ok` and rolling
    /// back on `Err`.
    pub async fn transaction<F, T>(&self, f: F) -> Result<T, StorageError>
    where
        F: FnOnce(&rusqlite::Transaction<'_>) -> rusqlite::Result<T> + Send + 'static,
        T: Send + 'static,
    {
        let inner = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || {
            let mut conn = inner.conn.lock();
            let tx = conn.transaction()?;
            let value = f(&tx)?;
            tx.commit()?;
            Ok(value)
        })
        .await?
    }

    /// Blocks the current thread while holding the writer lock.
    ///
    /// Intended for startup and migration call sites only; never call this
    /// from an async context, use [`DbHandle::read`] or [`DbHandle::write`].
    pub fn with_connection<F, T, E>(&self, f: F) -> Result<T, StorageError>
    where
        F: FnOnce(&mut Connection) -> Result<T, E>,
        E: Into<StorageError>,
    {
        let mut conn = self.inner.conn.lock();
        f(&mut conn).map_err(Into::into)
    }

    async fn run_blocking<F, T>(&self, f: F) -> Result<T, StorageError>
    where
        F: FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
        T: Send + 'static,
    {
        let inner = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || {
            let mut conn = inner.conn.lock();
            f(&mut conn).map_err(StorageError::from)
        })
        .await?
    }
}

fn configure_connection(conn: &Connection, file_backed: bool) -> Result<(), StorageError> {
    if file_backed {
        conn.pragma_update(None, "journal_mode", "WAL")?;
    }

    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;
         PRAGMA synchronous = NORMAL;",
    )?;

    if file_backed {
        let journal_mode: String =
            conn.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
        if !journal_mode.eq_ignore_ascii_case("wal") {
            return Err(StorageError::Pragma(format!(
                "expected journal_mode=wal, got `{journal_mode}`"
            )));
        }
    }

    let foreign_keys: i64 = conn.pragma_query_value(None, "foreign_keys", |row| row.get(0))?;
    if foreign_keys != 1 {
        return Err(StorageError::Pragma(format!(
            "expected foreign_keys=1, got `{foreign_keys}`"
        )));
    }

    let busy_timeout: i64 = conn.pragma_query_value(None, "busy_timeout", |row| row.get(0))?;
    if busy_timeout != BUSY_TIMEOUT_MS {
        return Err(StorageError::Pragma(format!(
            "expected busy_timeout={BUSY_TIMEOUT_MS}, got `{busy_timeout}`"
        )));
    }

    let synchronous: i64 = conn.pragma_query_value(None, "synchronous", |row| row.get(0))?;
    if synchronous != SYNCHRONOUS_NORMAL {
        return Err(StorageError::Pragma(format!(
            "expected synchronous={SYNCHRONOUS_NORMAL} (NORMAL), got `{synchronous}`"
        )));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn db_handle_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<DbHandle>();
    }

    #[test]
    fn file_database_creates_parent_dirs_and_applies_pragmas() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("raven.db");

        let db = DbHandle::open(&path).unwrap();

        assert!(path.exists());
        assert_eq!(db.path(), Some(path.as_path()));
        assert!(!db.is_in_memory());

        let journal_mode: String = db
            .with_connection(|conn| conn.pragma_query_value(None, "journal_mode", |row| row.get(0)))
            .unwrap();
        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");

        let foreign_keys: i64 = db
            .with_connection(|conn| conn.pragma_query_value(None, "foreign_keys", |row| row.get(0)))
            .unwrap();
        assert_eq!(foreign_keys, 1);

        let busy_timeout: i64 = db
            .with_connection(|conn| conn.pragma_query_value(None, "busy_timeout", |row| row.get(0)))
            .unwrap();
        assert_eq!(busy_timeout, 5000);

        let synchronous: i64 = db
            .with_connection(|conn| conn.pragma_query_value(None, "synchronous", |row| row.get(0)))
            .unwrap();
        assert_eq!(synchronous, SYNCHRONOUS_NORMAL);
    }

    #[test]
    fn in_memory_database_skips_wal_but_keeps_other_pragmas() {
        let db = DbHandle::open_in_memory().unwrap();
        assert!(db.is_in_memory());

        let journal_mode: String = db
            .with_connection(|conn| conn.pragma_query_value(None, "journal_mode", |row| row.get(0)))
            .unwrap();
        assert_eq!(journal_mode.to_ascii_lowercase(), "memory");

        let foreign_keys: i64 = db
            .with_connection(|conn| conn.pragma_query_value(None, "foreign_keys", |row| row.get(0)))
            .unwrap();
        assert_eq!(foreign_keys, 1);

        let busy_timeout: i64 = db
            .with_connection(|conn| conn.pragma_query_value(None, "busy_timeout", |row| row.get(0)))
            .unwrap();
        assert_eq!(busy_timeout, 5000);
    }

    #[tokio::test]
    async fn transaction_commits_on_ok_and_rolls_back_on_err() {
        let db = DbHandle::open_in_memory().unwrap();
        db.write(|conn| {
            conn.execute_batch("CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);")
        })
        .await
        .unwrap();

        db.transaction(|tx| tx.execute("INSERT INTO items (name) VALUES (?1)", ["committed"]))
            .await
            .unwrap();

        let count: i64 = db
            .read(|conn| conn.query_row("SELECT COUNT(*) FROM items", [], |row| row.get(0)))
            .await
            .unwrap();
        assert_eq!(count, 1);

        let result: Result<(), StorageError> = db
            .transaction(|tx| {
                tx.execute("INSERT INTO items (name) VALUES (?1)", ["rolled back"])?;
                Err(rusqlite::Error::InvalidQuery)
            })
            .await;
        assert!(result.is_err());

        let count: i64 = db
            .read(|conn| conn.query_row("SELECT COUNT(*) FROM items", [], |row| row.get(0)))
            .await
            .unwrap();
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn foreign_key_violations_are_rejected() {
        let db = DbHandle::open_in_memory().unwrap();
        db.write(|conn| {
            conn.execute_batch(
                "CREATE TABLE parent (id INTEGER PRIMARY KEY);
                 CREATE TABLE child (
                     id INTEGER PRIMARY KEY,
                     parent_id INTEGER NOT NULL REFERENCES parent(id)
                 );",
            )
        })
        .await
        .unwrap();

        let violation = db
            .write(|conn| conn.execute("INSERT INTO child (id, parent_id) VALUES (1, 99)", []))
            .await;

        match violation {
            Err(StorageError::Sqlite(rusqlite::Error::SqliteFailure(code, _))) => {
                assert_eq!(code.code, rusqlite::ErrorCode::ConstraintViolation);
            }
            other => panic!("expected constraint violation, got {other:?}"),
        }

        db.write(|conn| {
            conn.execute("INSERT INTO parent (id) VALUES (99)", [])?;
            conn.execute("INSERT INTO child (id, parent_id) VALUES (1, 99)", [])
        })
        .await
        .unwrap();
    }
}
