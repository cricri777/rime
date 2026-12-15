use rime_profile::{COLUMNS, Operator};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;
use std::path::Path;

pub const OPERATORS_SOURCE: &str = "GET_QUERY_OPERATOR_STATS";
pub const METADATA_SOURCE: &str = "SNOWFLAKE.ACCOUNT_USAGE.QUERY_HISTORY";

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS query (
    query_id TEXT PRIMARY KEY,
    account TEXT NOT NULL,
    captured_at INTEGER NOT NULL,
    operators_source TEXT NOT NULL,
    metadata TEXT,
    metadata_source TEXT,
    metadata_captured_at INTEGER
);
CREATE TABLE IF NOT EXISTS operator (
    query_id TEXT NOT NULL REFERENCES query(query_id) ON DELETE CASCADE,
    step_id INTEGER NOT NULL,
    operator_id INTEGER NOT NULL,
    parent_operators TEXT,
    operator_type TEXT NOT NULL,
    operator_statistics TEXT,
    execution_time_breakdown TEXT,
    operator_attributes TEXT,
    PRIMARY KEY (query_id, step_id, operator_id)
);
PRAGMA user_version = 1;
";

pub struct Store {
    db: Connection,
}

/// Raw query metadata: Snowflake's values as text, keyed by lowercase column name.
pub type Metadata = serde_json::Map<String, Value>;

/// What one capture saves: operator rows in `COLUMNS` order, and metadata when Snowflake had it.
pub struct Capture<'a> {
    pub query_id: &'a str,
    pub account: &'a str,
    pub captured_at: i64,
    pub operators: &'a [Vec<Option<String>>],
    pub metadata: Option<&'a Metadata>,
}

pub struct Captured {
    pub query_id: String,
    pub account: String,
    pub captured_at: i64,
    pub metadata: Option<Metadata>,
    pub metadata_captured_at: Option<i64>,
    pub operators: Vec<Operator>,
}

pub struct Summary {
    pub query_id: String,
    pub captured_at: i64,
    pub warehouse: Option<String>,
    pub elapsed_ms: Option<String>,
    pub operators: i64,
}

impl Store {
    /// Opens or creates the database with owner-only permissions.
    pub fn open(path: &Path) -> Result<Self, String> {
        use std::os::unix::fs::PermissionsExt;
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| format!("{dir:?}: {e}"))?;
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
        let db = Connection::open(path).map_err(|e| format!("{path:?}: {e}"))?;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        Self::init(db)
    }

    #[cfg(test)]
    pub fn memory() -> Self {
        Self::init(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn init(db: Connection) -> Result<Self, String> {
        db.execute_batch(&format!("PRAGMA foreign_keys = ON;{SCHEMA}"))
            .map_err(|e| e.to_string())?;
        Ok(Self { db })
    }

    /// Replaces a query's operators in one transaction; metadata from an earlier capture is kept when this one has none.
    pub fn save(&mut self, c: &Capture) -> Result<(), String> {
        let tx = self.db.transaction().map_err(|e| e.to_string())?;
        let metadata = c.metadata.map(|m| Value::Object(m.clone()).to_string());
        let metadata_at = c.metadata.map(|_| c.captured_at);
        tx.execute(
            "INSERT INTO query (query_id, account, captured_at, operators_source, metadata, metadata_source, metadata_captured_at)
             VALUES (?1, ?2, ?3, ?4, ?5, CASE WHEN ?5 IS NULL THEN NULL ELSE ?6 END, ?7)
             ON CONFLICT (query_id) DO UPDATE SET
               account = excluded.account,
               captured_at = excluded.captured_at,
               operators_source = excluded.operators_source,
               metadata = COALESCE(excluded.metadata, query.metadata),
               metadata_source = COALESCE(excluded.metadata_source, query.metadata_source),
               metadata_captured_at = COALESCE(excluded.metadata_captured_at, query.metadata_captured_at)",
            params![c.query_id, c.account, c.captured_at, OPERATORS_SOURCE, metadata, METADATA_SOURCE, metadata_at],
        )
        .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM operator WHERE query_id = ?1", [c.query_id])
            .map_err(|e| e.to_string())?;
        let sql = format!(
            "INSERT INTO operator (query_id, {}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            COLUMNS.join(", ")
        );
        let mut insert = tx.prepare(&sql).map_err(|e| e.to_string())?;
        for row in c.operators {
            let op = Operator::parse(row)?;
            insert
                .execute(params![
                    c.query_id,
                    op.step_id,
                    op.operator_id,
                    row[2],
                    row[3],
                    row[4],
                    row[5],
                    row[6]
                ])
                .map_err(|e| e.to_string())?;
        }
        drop(insert);
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn load(&self, query_id: &str) -> Result<Option<Captured>, String> {
        let head = self
            .db
            .query_row(
                "SELECT query_id, account, captured_at, metadata, metadata_captured_at FROM query WHERE query_id = ?1",
                [query_id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<i64>>(4)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some((query_id, account, captured_at, metadata, metadata_captured_at)) = head else {
            return Ok(None);
        };
        let metadata = match metadata {
            Some(m) => match serde_json::from_str(&m).map_err(|e| e.to_string())? {
                Value::Object(m) => Some(m),
                _ => return Err("stored metadata is not an object".into()),
            },
            None => None,
        };
        let sql = format!(
            "SELECT {} FROM operator WHERE query_id = ?1 ORDER BY step_id, operator_id",
            COLUMNS.join(", ")
        );
        let mut stmt = self.db.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([&query_id], |r| {
                (0..COLUMNS.len())
                    .map(|i| {
                        // Ids are stored as integers; `Operator::parse` reads text like the API's.
                        r.get::<_, rusqlite::types::Value>(i).map(|v| match v {
                            rusqlite::types::Value::Integer(n) => Some(n.to_string()),
                            rusqlite::types::Value::Text(s) => Some(s),
                            _ => None,
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|e| e.to_string())?;
        let mut operators = Vec::new();
        for row in rows {
            operators.push(Operator::parse(&row.map_err(|e| e.to_string())?)?);
        }
        Ok(Some(Captured {
            query_id,
            account,
            captured_at,
            metadata,
            metadata_captured_at,
            operators,
        }))
    }

    /// Captured queries, newest first.
    pub fn list(&self) -> Result<Vec<Summary>, String> {
        let mut stmt = self
            .db
            .prepare(
                "SELECT q.query_id, q.captured_at,
                        json_extract(q.metadata, '$.warehouse_name'),
                        json_extract(q.metadata, '$.total_elapsed_time'),
                        (SELECT COUNT(*) FROM operator o WHERE o.query_id = q.query_id)
                 FROM query q ORDER BY q.captured_at DESC, q.query_id",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Summary {
                    query_id: r.get(0)?,
                    captured_at: r.get(1)?,
                    warehouse: r.get(2)?,
                    elapsed_ms: r.get(3)?,
                    operators: r.get(4)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub const FIXTURE: &str = include_str!("../../../fixtures/operator_stats.json");
    const ID: &str = "01b2c3d4-0000-1111-0000-000000000001";

    fn metadata() -> Metadata {
        let mut m = Metadata::new();
        m.insert("warehouse_name".into(), "WH_DEMO".into());
        m.insert("total_elapsed_time".into(), "12345".into());
        m
    }

    fn capture<'a>(
        ops: &'a [Vec<Option<String>>],
        at: i64,
        metadata: Option<&'a Metadata>,
    ) -> Capture<'a> {
        Capture {
            query_id: ID,
            account: "DEMO",
            captured_at: at,
            operators: ops,
            metadata,
        }
    }

    #[test]
    fn a_capture_round_trips() {
        let rows = rime_profile::fixture_rows(FIXTURE).unwrap();
        let mut store = Store::memory();
        let meta = metadata();
        store.save(&capture(&rows, 100, Some(&meta))).unwrap();
        let c = store.load(ID).unwrap().unwrap();
        assert_eq!((c.account.as_str(), c.captured_at), ("DEMO", 100));
        assert_eq!(c.metadata, Some(meta));
        let expected: Vec<Operator> = rows.iter().map(|r| Operator::parse(r).unwrap()).collect();
        assert_eq!(c.operators, expected);
        assert!(store.load("other").unwrap().is_none());
    }

    #[test]
    fn a_recapture_replaces_operators_and_keeps_earlier_metadata() {
        let rows = rime_profile::fixture_rows(FIXTURE).unwrap();
        let mut store = Store::memory();
        let meta = metadata();
        store.save(&capture(&rows, 100, Some(&meta))).unwrap();
        store.save(&capture(&rows[..2], 200, None)).unwrap();
        let c = store.load(ID).unwrap().unwrap();
        assert_eq!(c.operators.len(), 2);
        assert_eq!(c.captured_at, 200);
        assert_eq!(c.metadata_captured_at, Some(100));
        assert_eq!(c.metadata, Some(meta));
    }

    #[test]
    fn a_bad_row_saves_nothing() {
        let mut rows = rime_profile::fixture_rows(FIXTURE).unwrap();
        rows[3][1] = None;
        let mut store = Store::memory();
        assert!(store.save(&capture(&rows, 100, None)).is_err());
        assert!(store.load(ID).unwrap().is_none());
    }

    #[test]
    fn list_reads_warehouse_and_elapsed_from_metadata() {
        let rows = rime_profile::fixture_rows(FIXTURE).unwrap();
        let mut store = Store::memory();
        let meta = metadata();
        store.save(&capture(&rows, 100, Some(&meta))).unwrap();
        let list = store.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].warehouse.as_deref(), Some("WH_DEMO"));
        assert_eq!(list[0].elapsed_ms.as_deref(), Some("12345"));
        assert_eq!(list[0].operators, 12);
    }
}
