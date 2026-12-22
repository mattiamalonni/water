//! The history: one row per day in a small SQLite file next to `config.json`
//! (`history.sqlite`). Settings and history used to share one JSON file that
//! was rewritten in full on every change; now a change touches one row, writes
//! are transactional, and the history can grow for years without slowing
//! anything down. macOS ships SQLite, so nothing extra is bundled.

use rusqlite::{Connection, params};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

/// Everything stored, as one map per column (what the charts consume).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Days {
    pub drank: BTreeMap<String, u32>,
    pub snoozed: BTreeMap<String, u32>,
    pub dismissed: BTreeMap<String, u32>,
    /// The daily goal in force on that day (older data may have none).
    pub goals: BTreeMap<String, u32>,
}

pub struct Store {
    conn: Connection,
    /// The last `load`, with what it was read at: see `version`.
    cache: std::cell::RefCell<Option<(Version, Arc<Days>)>>,
}

/// Changes whenever the data may have: rows written by this connection, and
/// SQLite's own counter of commits made by any other one.
type Version = (u64, i64);

/// A failed write must not look like a successful one: flag it and log (once
/// in a while) so the user can see it in the app's diagnostics/log.
fn report(err: rusqlite::Error) {
    crate::report_persistence_error("history.sqlite", err);
}

impl Store {
    fn init(conn: Connection) -> rusqlite::Result<Self> {
        // A tiny file written a few times an hour: the default rollback journal
        // keeps it a single file (no -wal / -shm companions to move around).
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS days (
                 day       TEXT PRIMARY KEY,
                 drank     INTEGER NOT NULL DEFAULT 0,
                 snoozed   INTEGER NOT NULL DEFAULT 0,
                 dismissed INTEGER NOT NULL DEFAULT 0,
                 goal      INTEGER
             );",
        )?;
        // Another process (the Windows settings window) may be writing.
        conn.busy_timeout(std::time::Duration::from_secs(2))?;
        Ok(Self {
            conn,
            cache: Default::default(),
        })
    }

    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn in_memory() -> Self {
        Self::init(Connection::open_in_memory().expect("in-memory database"))
            .expect("create the schema")
    }

    /// Make sure the row exists, then run one `UPDATE days SET <column> …`.
    fn touch(&self, day: &str, goal: Option<u32>) {
        if let Err(err) = self.conn.execute(
            "INSERT INTO days (day, goal) VALUES (?1, ?2) ON CONFLICT(day) DO NOTHING",
            params![day, goal],
        ) {
            report(err);
        }
    }

    /// Rows with nothing counted are not worth keeping.
    fn prune(&self, day: &str) {
        if let Err(err) = self.conn.execute(
            "DELETE FROM days WHERE day = ?1 AND drank = 0 AND snoozed = 0 AND dismissed = 0",
            params![day],
        ) {
            report(err);
        }
    }

    /// Glasses of a day (today's live counter is written through here). The
    /// goal is recorded so a later change of goal does not rewrite the past.
    pub fn set_drank(&self, day: &str, glasses: u32, goal: u32) {
        self.touch(day, Some(goal));
        if let Err(err) = self.conn.execute(
            "UPDATE days SET drank = ?2, goal = COALESCE(goal, ?3) WHERE day = ?1",
            params![day, glasses, goal],
        ) {
            report(err);
        }
        self.prune(day);
    }

    pub fn add_snooze(&self, day: &str, goal: u32) {
        self.touch(day, Some(goal));
        if let Err(err) = self.conn.execute(
            "UPDATE days SET snoozed = snoozed + 1 WHERE day = ?1",
            params![day],
        ) {
            report(err);
        }
    }

    pub fn add_dismissal(&self, day: &str, goal: u32) {
        self.touch(day, Some(goal));
        if let Err(err) = self.conn.execute(
            "UPDATE days SET dismissed = dismissed + 1 WHERE day = ?1",
            params![day],
        ) {
            report(err);
        }
    }

    /// Correct all three numbers of a day at once.
    pub fn set_counts(&self, day: &str, drank: u32, snoozed: u32, dismissed: u32, goal: u32) {
        self.touch(day, Some(goal));
        if let Err(err) = self.conn.execute(
            "UPDATE days SET drank = ?2, snoozed = ?3, dismissed = ?4 WHERE day = ?1",
            params![day, drank, snoozed, dismissed],
        ) {
            report(err);
        }
        self.prune(day);
    }

    pub fn erase_all(&self) {
        if let Err(err) = self.conn.execute("DELETE FROM days", []) {
            report(err);
        }
    }

    /// (drank, snoozed, dismissed) of one day.
    #[cfg(any(test, feature = "devtools"))]
    pub fn day(&self, day: &str) -> (u32, u32, u32) {
        self.conn
            .query_row(
                "SELECT drank, snoozed, dismissed FROM days WHERE day = ?1",
                params![day],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap_or((0, 0, 0))
    }

    pub fn day_count(&self) -> usize {
        self.conn
            .query_row("SELECT COUNT(*) FROM days", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0) as usize
    }

    fn version(&self) -> Version {
        let others = self
            .conn
            .query_row("PRAGMA data_version", [], |r| r.get(0))
            .unwrap_or(0);
        (self.conn.total_changes(), others)
    }

    /// Everything stored. Read from disk only when something has changed.
    pub fn load(&self) -> Arc<Days> {
        let version = self.version();
        if let Some((read_at, days)) = self.cache.borrow().as_ref() {
            if *read_at == version {
                return days.clone();
            }
        }
        let days = Arc::new(self.read());
        *self.cache.borrow_mut() = Some((version, days.clone()));
        days
    }

    fn read(&self) -> Days {
        let mut days = Days::default();
        let mut statement = match self
            .conn
            .prepare("SELECT day, drank, snoozed, dismissed, goal FROM days ORDER BY day")
        {
            Ok(statement) => statement,
            Err(err) => {
                report(err);
                return days;
            }
        };
        let rows = statement.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, u32>(1)?,
                r.get::<_, u32>(2)?,
                r.get::<_, u32>(3)?,
                r.get::<_, Option<u32>>(4)?,
            ))
        });
        for (day, drank, snoozed, dismissed, goal) in rows.into_iter().flatten().flatten() {
            if drank > 0 {
                days.drank.insert(day.clone(), drank);
            }
            if snoozed > 0 {
                days.snoozed.insert(day.clone(), snoozed);
            }
            if dismissed > 0 {
                days.dismissed.insert(day.clone(), dismissed);
            }
            if let Some(goal) = goal {
                days.goals.insert(day, goal);
            }
        }
        days
    }

    /// One-time import of the per-day maps older versions kept in
    /// `config.json`, in a single transaction.
    pub fn import(
        &mut self,
        drank: &BTreeMap<String, u32>,
        snoozed: &BTreeMap<String, u32>,
        dismissed: &BTreeMap<String, u32>,
    ) {
        let tx = match self.conn.transaction() {
            Ok(tx) => tx,
            Err(err) => {
                report(err);
                return;
            }
        };
        let mut all: BTreeMap<&String, (u32, u32, u32)> = BTreeMap::new();
        for (day, n) in drank {
            all.entry(day).or_default().0 = *n;
        }
        for (day, n) in snoozed {
            all.entry(day).or_default().1 = *n;
        }
        for (day, n) in dismissed {
            all.entry(day).or_default().2 = *n;
        }
        for (day, (d, s, x)) in all {
            if let Err(err) = tx.execute(
                "INSERT INTO days (day, drank, snoozed, dismissed) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(day) DO UPDATE SET
                   drank = MAX(drank, excluded.drank),
                   snoozed = MAX(snoozed, excluded.snoozed),
                   dismissed = MAX(dismissed, excluded.dismissed)",
                params![day, d, s, x],
            ) {
                report(err);
            }
        }
        if let Err(err) = tx.commit() {
            report(err);
        }
    }
}

fn db_path() -> PathBuf {
    crate::config::Config::path().with_file_name("history.sqlite")
}

/// The app-wide store. If the file can't be opened the history lives in memory
/// for this run instead of stopping the app (and says so on stderr).
pub fn global() -> &'static Mutex<Store> {
    static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
    STORE.get_or_init(|| {
        // Tests must never touch the real history.
        if cfg!(test) {
            return Mutex::new(Store::in_memory());
        }
        if let Some(parent) = db_path().parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                crate::report_persistence_error("the history directory", err);
            }
        }
        match Store::open(&db_path()) {
            Ok(store) => Mutex::new(store),
            Err(err) => {
                crate::report_persistence_error("history.sqlite (using memory for this run)", err);
                Mutex::new(Store::in_memory())
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_is_cached_until_something_is_written() {
        let store = Store::in_memory();
        let first = store.load();
        assert!(Arc::ptr_eq(&first, &store.load()));
        store.add_snooze("2026-12-10", 8);
        assert_eq!(store.load().snoozed.get("2026-12-10"), Some(&1));
    }

    #[test]
    fn counters_accumulate_per_day_and_empty_rows_disappear() {
        let store = Store::in_memory();
        store.set_drank("2026-12-10", 8, 8);
        store.add_snooze("2026-12-10", 8);
        store.add_snooze("2026-12-10", 8);
        store.add_dismissal("2026-12-11", 8);
        assert_eq!(store.day("2026-12-10"), (8, 2, 0));
        assert_eq!(store.day("2026-12-11"), (0, 0, 1));
        assert_eq!(store.day_count(), 2);

        let days = store.load();
        assert_eq!(days.drank.get("2026-12-10"), Some(&8));
        assert_eq!(days.snoozed.get("2026-12-10"), Some(&2));
        assert_eq!(days.dismissed.get("2026-12-11"), Some(&1));
        assert!(!days.drank.contains_key("2026-12-11"));

        // Zeroing everything removes the row.
        store.set_counts("2026-12-11", 0, 0, 0, 8);
        assert_eq!(store.day_count(), 1);
    }

    #[test]
    fn goal_of_a_day_is_remembered_and_not_rewritten() {
        let store = Store::in_memory();
        store.set_drank("2026-12-10", 6, 8);
        store.set_drank("2026-12-10", 9, 12); // the goal changed later
        assert_eq!(store.load().goals.get("2026-12-10"), Some(&8));
    }

    #[test]
    fn importing_the_old_json_maps_is_idempotent() {
        let mut store = Store::in_memory();
        let drank: BTreeMap<String, u32> = [("2026-12-10".to_string(), 7)].into();
        let snoozed: BTreeMap<String, u32> =
            [("2026-12-10".to_string(), 2), ("2026-12-09".to_string(), 1)].into();
        let dismissed = BTreeMap::new();
        store.import(&drank, &snoozed, &dismissed);
        store.import(&drank, &snoozed, &dismissed);
        assert_eq!(store.day("2026-12-10"), (7, 2, 0));
        assert_eq!(store.day("2026-12-09"), (0, 1, 0));
        assert_eq!(store.day_count(), 2);
    }

    #[test]
    fn erase_all_empties_the_table() {
        let store = Store::in_memory();
        store.set_drank("2026-12-10", 3, 8);
        store.erase_all();
        assert_eq!(*store.load(), Days::default());
    }
}
