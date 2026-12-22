use crate::session::{Rows, Session};
use crate::store::Metadata;
use rime_profile::COLUMNS;
use serde_json::Value;
use std::fmt;

/// `ACCOUNT_USAGE.QUERY_HISTORY` columns kept as query metadata.
const METADATA_COLUMNS: [&str; 18] = [
    "query_text",
    "database_name",
    "schema_name",
    "role_name",
    "warehouse_name",
    "warehouse_size",
    "execution_status",
    "error_message",
    "start_time",
    "end_time",
    "total_elapsed_time",
    "bytes_scanned",
    "partitions_scanned",
    "partitions_total",
    "bytes_spilled_to_local_storage",
    "bytes_spilled_to_remote_storage",
    "queued_overload_time",
    "query_parameterized_hash",
];

const RETENTION_SECS: i64 = 14 * 86_400;
const NO_METADATA_YET: &str = "no query metadata yet: ACCOUNT_USAGE.QUERY_HISTORY lags up to 45 minutes; run `rime capture` again later to add it";

/// Whether `id` has the UUID shape of a Snowflake query ID; checked before the ID goes into SQL,
/// because `GET_QUERY_OPERATOR_STATS` takes a literal and documents no bind variable.
pub fn valid_query_id(id: &str) -> bool {
    id.split('-').map(str::len).eq([8, 4, 4, 4, 12])
        && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

fn operators_sql(id: &str) -> String {
    format!(
        "SELECT {} FROM TABLE(GET_QUERY_OPERATOR_STATS('{id}')) ORDER BY step_id, operator_id",
        COLUMNS.join(", ")
    )
}

// The 30-day window keeps the scan small and still finds queries just past the 14-day retention.
fn metadata_sql() -> String {
    format!(
        "SELECT {} FROM SNOWFLAKE.ACCOUNT_USAGE.QUERY_HISTORY WHERE query_id = ? AND start_time >= DATEADD(day, -30, CURRENT_TIMESTAMP())",
        METADATA_COLUMNS.join(", ")
    )
}

/// Why a capture got no operators.
#[derive(Debug, PartialEq)]
pub enum Problem {
    NotVisible(String),
    Running,
    TooOld,
    NotFound,
    Failed(String),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NotVisible(why) => write!(
                f,
                "the query is not visible to this role: {why}; GET_QUERY_OPERATOR_STATS needs OPERATE or MONITOR on the query's warehouse"
            ),
            Self::Running => write!(
                f,
                "the query has not completed; Snowflake only profiles completed queries"
            ),
            Self::TooOld => write!(
                f,
                "the query is older than 14 days, past Snowflake's operator statistics retention"
            ),
            Self::NotFound => write!(
                f,
                "no operators found: the query does not exist, is not visible to this role, or is older than 14 days"
            ),
            Self::Failed(why) => write!(f, "GET_QUERY_OPERATOR_STATS failed: {why}"),
        }
    }
}

fn classify_error(message: &str) -> Problem {
    let m = message.to_ascii_lowercase();
    if ["privilege", "not authorized", "access denied"]
        .iter()
        .any(|k| m.contains(k))
    {
        Problem::NotVisible(message.into())
    } else if ["not completed", "still running", "in progress"]
        .iter()
        .any(|k| m.contains(k))
    {
        Problem::Running
    } else {
        Problem::Failed(message.into())
    }
}

// Uses the metadata, when there is any, to explain an empty operator list.
fn classify_empty(metadata: Option<&Metadata>, now: i64) -> Problem {
    let Some(m) = metadata else {
        return Problem::NotFound;
    };
    let get = |k: &str| m.get(k).and_then(Value::as_str);
    if matches!(
        get("execution_status"),
        Some("RUNNING" | "QUEUED" | "RESUMING_WAREHOUSE" | "BLOCKED")
    ) {
        return Problem::Running;
    }
    let started = get("start_time")
        .and_then(|t| t.split(['.', ' ']).next())
        .and_then(|t| t.parse::<i64>().ok());
    if started.is_some_and(|s| now - s > RETENTION_SECS) {
        return Problem::TooOld;
    }
    Problem::NotVisible("Snowflake returned no operators for a query it lists".into())
}

fn metadata_of(rows: &Rows) -> Option<Metadata> {
    let row = rows.rows.first()?;
    Some(
        rows.cols
            .iter()
            .zip(row)
            .map(|(c, v)| (c.clone(), v.clone().map_or(Value::Null, Value::String)))
            .collect(),
    )
}

pub struct Fetched {
    pub operators: Vec<Vec<Option<String>>>,
    pub metadata: Option<Metadata>,
    pub warnings: Vec<String>,
}

/// Runs the two read-only statements of a capture; missing metadata is a warning, missing operators an error.
pub async fn fetch(s: &Session, id: &str, now: i64) -> Result<Fetched, String> {
    if !valid_query_id(id) {
        return Err(format!("'{id}' is not a Snowflake query ID"));
    }
    let operators = s.query(&operators_sql(id), &[]).await;
    let mut warnings = Vec::new();
    let metadata = match s.query(&metadata_sql(), &[id]).await {
        Ok(rows) => metadata_of(&rows),
        Err(e) => {
            warnings.push(format!(
                "no query metadata from {}: {e}",
                crate::store::METADATA_SOURCE
            ));
            None
        }
    };
    let operators = operators.map_err(|e| classify_error(&e).to_string())?;
    if operators.rows.is_empty() {
        return Err(classify_empty(metadata.as_ref(), now).to_string());
    }
    if metadata.is_none() && warnings.is_empty() {
        warnings.push(NO_METADATA_YET.into());
    }
    Ok(Fetched {
        operators: operators.rows,
        metadata,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn meta(pairs: &[(&str, &str)]) -> Metadata {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), Value::String(v.to_string())))
            .collect()
    }

    #[test]
    fn query_ids_must_have_the_uuid_shape() {
        assert!(valid_query_id("01a8f330-0507-3f5b-0000-43830248e09a"));
        for bad in [
            "",
            "01a8f330-0507-3f5b-0000-43830248e09",
            "01a8f330-0507-3f5b-0000-43830248e09a-",
            "01a8f330x0507-3f5b-0000-43830248e09a",
            "01a8f330-0507-3f5b-0000-4383024'e09a",
            "zzzzzzzz-0507-3f5b-0000-43830248e09a",
        ] {
            assert!(!valid_query_id(bad), "{bad}");
        }
    }

    #[test]
    fn statements_select_explicit_columns_and_bind_the_metadata_filter() {
        let ops = operators_sql("01a8f330-0507-3f5b-0000-43830248e09a");
        assert!(ops.starts_with("SELECT step_id, operator_id, parent_operators,"));
        assert!(ops.contains("GET_QUERY_OPERATOR_STATS('01a8f330-0507-3f5b-0000-43830248e09a')"));
        let m = metadata_sql();
        assert!(m.contains("WHERE query_id = ?") && !m.contains('*'));
    }

    #[test]
    fn errors_are_classified_by_message() {
        assert!(matches!(
            classify_error("Insufficient privileges to operate on warehouse"),
            Problem::NotVisible(_)
        ));
        assert_eq!(classify_error("Query is still running"), Problem::Running);
        assert_eq!(
            classify_error("SQL compilation error"),
            Problem::Failed("SQL compilation error".into())
        );
    }

    #[test]
    fn empty_operators_are_explained_with_metadata() {
        assert_eq!(classify_empty(None, NOW), Problem::NotFound);
        let running = meta(&[("execution_status", "RUNNING")]);
        assert_eq!(classify_empty(Some(&running), NOW), Problem::Running);
        let old = format!("{}.123000000", NOW - 20 * 86_400);
        let old = meta(&[("execution_status", "SUCCESS"), ("start_time", &old)]);
        assert_eq!(classify_empty(Some(&old), NOW), Problem::TooOld);
        let recent = format!("{}.000000000 1440", NOW - 3600);
        let recent = meta(&[("execution_status", "SUCCESS"), ("start_time", &recent)]);
        assert!(matches!(
            classify_empty(Some(&recent), NOW),
            Problem::NotVisible(_)
        ));
    }

    #[test]
    fn metadata_keeps_nulls_and_column_names() {
        let rows = Rows {
            cols: vec!["warehouse_name".into(), "error_message".into()],
            rows: vec![vec![Some("WH".into()), None]],
        };
        let m = metadata_of(&rows).unwrap();
        assert_eq!(m["warehouse_name"], "WH");
        assert_eq!(m["error_message"], Value::Null);
        let empty = Rows {
            cols: vec![],
            rows: vec![],
        };
        assert!(metadata_of(&empty).is_none());
    }
}
