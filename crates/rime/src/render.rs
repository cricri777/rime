use crate::session::format_epoch;
use crate::store::{Captured, METADATA_SOURCE, OPERATORS_SOURCE, Summary};
use rime_profile::tree;
use serde_json::{Value, json};

/// `12500` as `12,500`.
fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn utc(epoch: i64) -> String {
    format!("{} UTC", format_epoch(&epoch.to_string()))
}

fn iso(epoch: i64) -> String {
    format!("{}Z", format_epoch(&epoch.to_string()).replace(' ', "T"))
}

fn seconds(ms: &str) -> Option<String> {
    ms.parse::<f64>()
        .ok()
        .map(|ms| format!("{:.1} s", ms / 1000.0))
}

fn number(v: &str) -> String {
    v.parse::<f64>()
        .map_or(v.to_string(), |n| thousands(n as u64))
}

// Right-aligns every column but the last.
fn table(header: &[&str], rows: &[Vec<String>]) -> String {
    let last = header.len() - 1;
    let widths: Vec<usize> = (0..last)
        .map(|i| {
            rows.iter()
                .map(|r| r[i].chars().count())
                .chain([header[i].len()])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let line = |cells: Vec<&str>| {
        let mut s: String = cells[..last]
            .iter()
            .zip(&widths)
            .map(|(c, w)| format!("{c:>w$}  "))
            .collect();
        s.push_str(cells[last]);
        s.trim_end().to_string() + "\n"
    };
    let mut out = line(header.to_vec());
    for r in rows {
        out += &line(r.iter().map(String::as_str).collect());
    }
    out
}

/// The query header and one operator tree per step.
pub fn show_table(c: &Captured) -> String {
    let mut out = format!("Query      {}\nAccount    {}\n", c.query_id, c.account);
    out += &format!(
        "Operators  captured {} from {OPERATORS_SOURCE}\n",
        utc(c.captured_at)
    );
    match (&c.metadata, c.metadata_captured_at) {
        (Some(m), Some(at)) => {
            out += &format!("Metadata   captured {} from {METADATA_SOURCE}\n", utc(at));
            let get = |k: &str| m.get(k).and_then(Value::as_str);
            if let Some(wh) = get("warehouse_name") {
                out += &format!(
                    "Warehouse  {wh} ({})\n",
                    get("warehouse_size").unwrap_or("size unknown")
                );
            }
            let mut status = vec![
                get("execution_status")
                    .unwrap_or("status unknown")
                    .to_string(),
            ];
            status.extend(get("start_time").map(|t| format!("started {} UTC", format_epoch(t))));
            status.extend(
                get("total_elapsed_time")
                    .and_then(seconds)
                    .map(|s| format!("elapsed {s}")),
            );
            out += &format!("Status     {}\n", status.join(", "));
            if let (Some(s), Some(t)) = (get("partitions_scanned"), get("partitions_total")) {
                out += &format!("Partitions {} of {} scanned\n", number(s), number(t));
            }
            if let (Some(l), Some(r)) = (
                get("bytes_spilled_to_local_storage"),
                get("bytes_spilled_to_remote_storage"),
            ) {
                out += &format!(
                    "Spilled    {} bytes local, {} bytes remote\n",
                    number(l),
                    number(r)
                );
            }
            if let Some(text) = get("query_text") {
                let first: String = text
                    .lines()
                    .next()
                    .unwrap_or("")
                    .chars()
                    .take(100)
                    .collect();
                out += &format!("Text       {first}\n");
            }
        }
        _ => {
            out += "Metadata   not captured yet: run `rime capture` again once ACCOUNT_USAGE has the query\n"
        }
    }
    let dash = || "-".to_string();
    for step in tree(&c.operators) {
        out += &format!("\nStep {}\n", step.step_id);
        let rows: Vec<Vec<String>> = step
            .lines
            .iter()
            .map(|l| {
                let op = &c.operators[l.index];
                let mut name = match l.depth {
                    0 => String::new(),
                    d => "   ".repeat(d - 1) + "└─ ",
                };
                name += &op.operator_type;
                if let Some(label) = op.label() {
                    name += &format!(" {label}");
                }
                if !l.other_parents.is_empty() {
                    let others: Vec<String> = l.other_parents.iter().map(u32::to_string).collect();
                    name += &format!(" (also under {})", others.join(", "));
                }
                vec![
                    op.operator_id.to_string(),
                    op.time_share().map_or_else(dash, |p| format!("{p:.1}%")),
                    op.input_rows().map_or_else(dash, thousands),
                    op.output_rows().map_or_else(dash, thousands),
                    name,
                ]
            })
            .collect();
        out += &table(&["OP", "TIME", "ROWS IN", "ROWS OUT", "OPERATOR"], &rows);
    }
    out
}

/// The capture with Snowflake's raw values, in tree order.
pub fn show_json(c: &Captured) -> String {
    let steps: Vec<Value> = tree(&c.operators)
        .iter()
        .map(|s| {
            let ops: Vec<Value> = s
                .lines
                .iter()
                .map(|l| {
                    let op = &c.operators[l.index];
                    json!({
                        "operator_id": op.operator_id,
                        "parent_operators": op.parent_ids,
                        "depth": l.depth,
                        "operator_type": op.operator_type,
                        "operator_statistics": op.statistics,
                        "execution_time_breakdown": op.time_breakdown,
                        "operator_attributes": op.attributes,
                    })
                })
                .collect();
            json!({"step_id": s.step_id, "operators": ops})
        })
        .collect();
    let metadata = c
        .metadata
        .as_ref()
        .zip(c.metadata_captured_at)
        .map(|(m, at)| json!({"source": METADATA_SOURCE, "captured_at": iso(at), "values": m}));
    let v = json!({
        "query_id": c.query_id,
        "account": c.account,
        "operators": {"source": OPERATORS_SOURCE, "captured_at": iso(c.captured_at)},
        "metadata": metadata,
        "steps": steps,
    });
    serde_json::to_string_pretty(&v).unwrap_or_default() + "\n"
}

pub fn list_table(list: &[Summary]) -> String {
    let rows: Vec<Vec<String>> = list
        .iter()
        .map(|s| {
            vec![
                format_epoch(&s.captured_at.to_string()),
                s.elapsed_ms
                    .as_deref()
                    .and_then(seconds)
                    .unwrap_or("-".into()),
                s.operators.to_string(),
                s.warehouse.clone().unwrap_or("-".into()),
                s.query_id.clone(),
            ]
        })
        .collect();
    table(
        &[
            "CAPTURED (UTC)",
            "ELAPSED",
            "OPERATORS",
            "WAREHOUSE",
            "QUERY ID",
        ],
        &rows,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rime_profile::{Operator, fixture_rows};

    fn captured(metadata: bool) -> Captured {
        let rows = fixture_rows(include_str!("../../../fixtures/operator_stats.json")).unwrap();
        let mut m = crate::store::Metadata::new();
        for (k, v) in [
            ("warehouse_name", "WH_DEMO"),
            ("warehouse_size", "Medium"),
            ("execution_status", "SUCCESS"),
            ("start_time", "1700000000.000000000"),
            ("total_elapsed_time", "12345"),
            ("partitions_scanned", "9804"),
            ("partitions_total", "10044"),
        ] {
            m.insert(k.into(), v.into());
        }
        Captured {
            query_id: "01b2c3d4-0000-1111-0000-000000000001".into(),
            account: "DEMO".into(),
            captured_at: 1_700_000_100,
            metadata: metadata.then_some(m),
            metadata_captured_at: metadata.then_some(1_700_000_100),
            operators: rows.iter().map(|r| Operator::parse(r).unwrap()).collect(),
        }
    }

    #[test]
    fn thousands_are_separated_with_commas() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(12_500), "12,500");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }

    #[test]
    fn the_table_shows_metadata_and_an_indented_tree() {
        let out = show_table(&captured(true));
        assert!(out.contains("Warehouse  WH_DEMO (Medium)"));
        assert!(
            out.contains("Status     SUCCESS, started 2023-11-14 22:13:20 UTC, elapsed 12.3 s")
        );
        assert!(out.contains("Partitions 9,804 of 10,044 scanned"));
        assert!(out.contains("Step 1\n") && out.contains("Step 2\n"));
        assert!(out.contains("48.0%"));
        assert!(out.contains("         └─ TableScan DEMO_DB.SALES.ORDERS"));
        assert!(out.contains("└─ WithClause RECENT (also under 3)"));
    }

    #[test]
    fn the_table_says_when_metadata_is_missing() {
        let out = show_table(&captured(false));
        assert!(out.contains("Metadata   not captured yet"));
        assert!(!out.contains("Warehouse"));
    }

    #[test]
    fn json_keeps_raw_values_in_tree_order() {
        let v: Value = serde_json::from_str(&show_json(&captured(true))).unwrap();
        assert_eq!(v["operators"]["captured_at"], "2023-11-14T22:15:00Z");
        assert_eq!(v["metadata"]["values"]["warehouse_name"], "WH_DEMO");
        let step2 = &v["steps"][1]["operators"];
        assert_eq!(step2[3]["operator_id"], 4);
        assert_eq!(step2[3]["parent_operators"], json!([2, 3]));
        assert_eq!(step2[3]["depth"], 3);
        assert_eq!(
            v["steps"][0]["operators"][4]["operator_statistics"]["pruning"]["partitions_total"],
            10000
        );
        let none: Value = serde_json::from_str(&show_json(&captured(false))).unwrap();
        assert_eq!(none["metadata"], Value::Null);
    }

    #[test]
    fn list_shows_one_aligned_row_per_capture() {
        let s = Summary {
            query_id: "q".into(),
            captured_at: 1_700_000_000,
            warehouse: None,
            elapsed_ms: Some("1500".into()),
            operators: 3,
        };
        let out = list_table(&[s]);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(
            lines[0],
            "     CAPTURED (UTC)  ELAPSED  OPERATORS  WAREHOUSE  QUERY ID"
        );
        assert_eq!(
            lines[1],
            "2023-11-14 22:13:20    1.5 s          3          -  q"
        );
    }
}
