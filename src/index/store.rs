use crate::domain::{AppError, Preferences, Quality, SourceKind, ThreadSummary};
use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, AppError> {
        let store = Self {
            path: path.to_path_buf(),
        };
        let connection = store.connection()?;
        connection.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS preferences (
               id INTEGER PRIMARY KEY CHECK (id = 1),
               payload TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS threads_v2 (
               source TEXT NOT NULL,
               id TEXT NOT NULL,
               payload TEXT NOT NULL,
               last_event_at TEXT NOT NULL,
               PRIMARY KEY (source, id)
             );
             CREATE INDEX IF NOT EXISTS threads_v2_recent
               ON threads_v2(source, last_event_at DESC);",
        )?;
        Ok(store)
    }

    fn connection(&self) -> Result<Connection, AppError> {
        Ok(Connection::open(&self.path)?)
    }

    pub fn load_preferences(&self) -> Result<Preferences, AppError> {
        let connection = self.connection()?;
        let result =
            connection.query_row("SELECT payload FROM preferences WHERE id = 1", [], |row| {
                row.get::<_, String>(0)
            });
        match result {
            Ok(payload) => serde_json::from_str(&payload)
                .map_err(|error| AppError::new("cache_error", error.to_string())),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(Preferences::default()),
            Err(error) => Err(error.into()),
        }
    }

    pub fn save_preferences(&self, preferences: &Preferences) -> Result<(), AppError> {
        let payload = serde_json::to_string(preferences)
            .map_err(|error| AppError::new("cache_error", error.to_string()))?;
        self.connection()?.execute(
            "INSERT INTO preferences(id, payload) VALUES(1, ?1)
             ON CONFLICT(id) DO UPDATE SET payload = excluded.payload",
            [payload],
        )?;
        Ok(())
    }

    pub fn load_threads(&self, source: SourceKind) -> Result<Vec<ThreadSummary>, AppError> {
        let connection = self.connection()?;
        let mut statement = connection.prepare(
            "SELECT payload FROM threads_v2 WHERE source = ?1 ORDER BY last_event_at DESC, id ASC",
        )?;
        let rows = statement.query_map([source.as_str()], |row| row.get::<_, String>(0))?;
        let mut threads = Vec::new();
        for row in rows {
            let payload = row?;
            if let Ok(thread) = serde_json::from_str(&payload) {
                threads.push(thread);
            }
        }
        Ok(threads)
    }

    pub fn replace_threads(
        &self,
        source: SourceKind,
        threads: &[ThreadSummary],
    ) -> Result<(), AppError> {
        let mut connection = self.connection()?;
        let transaction = connection.transaction()?;
        transaction.execute(
            "DELETE FROM threads_v2 WHERE source = ?1",
            [source.as_str()],
        )?;
        {
            let mut statement = transaction.prepare(
                "INSERT INTO threads_v2(source, id, payload, last_event_at) VALUES(?1, ?2, ?3, ?4)",
            )?;
            for thread in threads {
                let payload = serde_json::to_string(thread)
                    .map_err(|error| AppError::new("cache_error", error.to_string()))?;
                statement.execute(params![
                    source.as_str(),
                    thread.id,
                    payload,
                    thread.last_event_at
                ])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }
}

#[allow(dead_code)]
fn _quality_schema_anchor(_: Quality) {}
