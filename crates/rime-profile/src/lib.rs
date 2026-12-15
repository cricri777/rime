//! Pure query profile model: no I/O, storage or Snowflake imports.

use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Columns of `GET_QUERY_OPERATOR_STATS` that rime keeps, in the order `Operator::parse` reads them.
pub const COLUMNS: [&str; 7] = [
    "step_id",
    "operator_id",
    "parent_operators",
    "operator_type",
    "operator_statistics",
    "execution_time_breakdown",
    "operator_attributes",
];

/// One operator of a query, with its VARIANT columns kept as raw JSON.
#[derive(Debug, Clone, PartialEq)]
pub struct Operator {
    pub step_id: u32,
    pub operator_id: u32,
    pub parent_ids: Vec<u32>,
    pub operator_type: String,
    pub statistics: Value,
    pub time_breakdown: Value,
    pub attributes: Value,
}

fn json(col: &str, v: Option<&str>) -> Result<Value, String> {
    v.map_or(Ok(Value::Null), |s| {
        serde_json::from_str(s).map_err(|e| format!("{col}: {e}"))
    })
}

fn id(col: &str, v: Option<&str>) -> Result<u32, String> {
    v.ok_or(format!("{col} is NULL"))?
        .trim()
        .parse()
        .map_err(|e| format!("{col}: {e}"))
}

fn count(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_f64().map(|f| f as u64))
}

impl Operator {
    /// Parses a row shaped like the Snowflake API's: every value as text, `None` for NULL.
    pub fn parse(row: &[Option<String>]) -> Result<Self, String> {
        let [step, op, parents, kind, stats, breakdown, attrs] = row else {
            return Err(format!(
                "expected {} columns, got {}",
                COLUMNS.len(),
                row.len()
            ));
        };
        let parent_ids = match json(COLUMNS[2], parents.as_deref())? {
            Value::Null => Vec::new(),
            Value::Array(a) => a
                .iter()
                .map(|p| count(p).and_then(|p| u32::try_from(p).ok()))
                .collect::<Option<_>>()
                .ok_or("parent_operators: not an operator id")?,
            _ => return Err("parent_operators: not an array".into()),
        };
        Ok(Self {
            step_id: id(COLUMNS[0], step.as_deref())?,
            operator_id: id(COLUMNS[1], op.as_deref())?,
            parent_ids,
            operator_type: kind.clone().ok_or("operator_type is NULL")?,
            statistics: json(COLUMNS[4], stats.as_deref())?,
            time_breakdown: json(COLUMNS[5], breakdown.as_deref())?,
            attributes: json(COLUMNS[6], attrs.as_deref())?,
        })
    }

    pub fn input_rows(&self) -> Option<u64> {
        count(&self.statistics["input_rows"])
    }

    pub fn output_rows(&self) -> Option<u64> {
        count(&self.statistics["output_rows"])
    }

    /// `overall_percentage` exactly as Snowflake reports it.
    pub fn time_share(&self) -> Option<f64> {
        self.time_breakdown["overall_percentage"].as_f64()
    }

    /// The attribute that best names what the operator works on, such as its table or join condition.
    pub fn label(&self) -> Option<&str> {
        [
            "table_name",
            "object_name",
            "name",
            "location",
            "stage_name",
            "equality_join_condition",
            "filter_condition",
        ]
        .iter()
        .find_map(|k| self.attributes[*k].as_str())
    }
}

/// One operator in tree order: its index in the input, its depth, and its parents other than the one it is shown under.
#[derive(Debug, PartialEq)]
pub struct Line {
    pub index: usize,
    pub depth: usize,
    pub other_parents: Vec<u32>,
}

/// The operators of one step, depth first from the roots.
#[derive(Debug, PartialEq)]
pub struct Step {
    pub step_id: u32,
    pub lines: Vec<Line>,
}

/// Builds each step's tree: an operator with several parents is shown once, and a cycle cannot loop.
pub fn tree(ops: &[Operator]) -> Vec<Step> {
    let mut steps: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, op) in ops.iter().enumerate() {
        steps.entry(op.step_id).or_default().push(i);
    }
    steps
        .into_iter()
        .map(|(step_id, mut idx)| {
            idx.sort_by_key(|&i| ops[i].operator_id);
            let ids: HashSet<u32> = idx.iter().map(|&i| ops[i].operator_id).collect();
            let mut children: HashMap<u32, Vec<usize>> = HashMap::new();
            for &i in &idx {
                for p in &ops[i].parent_ids {
                    children.entry(*p).or_default().push(i);
                }
            }
            let mut walk = Walk {
                ops,
                children,
                seen: HashSet::new(),
                lines: Vec::new(),
            };
            // Roots first, then whatever a cycle left unreachable.
            let roots = idx
                .iter()
                .filter(|&&i| !ops[i].parent_ids.iter().any(|p| ids.contains(p)));
            for &i in roots.chain(&idx) {
                walk.visit(i, 0, None);
            }
            Step {
                step_id,
                lines: walk.lines,
            }
        })
        .collect()
}

struct Walk<'a> {
    ops: &'a [Operator],
    children: HashMap<u32, Vec<usize>>,
    seen: HashSet<usize>,
    lines: Vec<Line>,
}

impl Walk<'_> {
    fn visit(&mut self, i: usize, depth: usize, via: Option<u32>) {
        if !self.seen.insert(i) {
            return;
        }
        let op = &self.ops[i];
        let other_parents = op
            .parent_ids
            .iter()
            .copied()
            .filter(|p| Some(*p) != via)
            .collect();
        self.lines.push(Line {
            index: i,
            depth,
            other_parents,
        });
        let children = self.children.get(&op.operator_id).cloned();
        for c in children.into_iter().flatten() {
            self.visit(c, depth + 1, Some(op.operator_id));
        }
    }
}

/// Turns a JSON array of operator objects into API-shaped rows, for synthetic fixtures.
pub fn fixture_rows(json: &str) -> Result<Vec<Vec<Option<String>>>, String> {
    let objects: Vec<Value> = serde_json::from_str(json).map_err(|e| e.to_string())?;
    Ok(objects
        .iter()
        .map(|o| {
            COLUMNS
                .iter()
                .map(|c| match &o[*c] {
                    Value::Null => None,
                    Value::String(s) => Some(s.clone()),
                    v => Some(v.to_string()),
                })
                .collect()
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../../fixtures/operator_stats.json");

    fn fixture() -> Vec<Operator> {
        fixture_rows(FIXTURE)
            .unwrap()
            .iter()
            .map(|r| Operator::parse(r).unwrap())
            .collect()
    }

    fn op(step: u32, id: u32, parents: &[u32]) -> Operator {
        Operator {
            step_id: step,
            operator_id: id,
            parent_ids: parents.to_vec(),
            operator_type: "Filter".into(),
            statistics: Value::Null,
            time_breakdown: Value::Null,
            attributes: Value::Null,
        }
    }

    fn shape(step: &Step, ops: &[Operator]) -> Vec<(u32, usize)> {
        step.lines
            .iter()
            .map(|l| (ops[l.index].operator_id, l.depth))
            .collect()
    }

    #[test]
    fn parses_api_rows_with_nulls_and_variant_text() {
        let ops = fixture();
        assert_eq!(ops.len(), 12);
        let scan = &ops[4];
        assert_eq!((scan.step_id, scan.operator_id), (1, 4));
        assert_eq!(scan.parent_ids, [3]);
        assert_eq!(scan.output_rows(), Some(50_000));
        assert_eq!(scan.input_rows(), None);
        assert_eq!(scan.time_share(), Some(48.0));
        assert_eq!(scan.label(), Some("DEMO_DB.SALES.ORDERS"));
        assert!(ops[0].parent_ids.is_empty());
        assert_eq!(ops[3].label(), Some("(O.CUSTOMER_ID = C.ID)"));
        assert_eq!(ops[7].label(), None);
    }

    #[test]
    fn parse_accepts_pretty_printed_arrays_and_rejects_bad_rows() {
        let row = |parents: &str, id: &str| {
            vec![
                Some("1".into()),
                Some(id.into()),
                Some(parents.into()),
                Some("Sort".into()),
                None,
                None,
                None,
            ]
        };
        let op = Operator::parse(&row("[\n  2,\n  3\n]", "4")).unwrap();
        assert_eq!(op.parent_ids, [2, 3]);
        assert_eq!(op.statistics, Value::Null);
        assert!(Operator::parse(&row("[", "4")).is_err());
        assert!(Operator::parse(&row("{}", "4")).is_err());
        assert!(Operator::parse(&row("[1]", "x")).is_err());
        assert!(Operator::parse(&row("[1]", "4")[..3]).is_err());
    }

    #[test]
    fn steps_are_separate_trees_in_depth_first_order() {
        let ops = fixture();
        let steps = tree(&ops);
        assert_eq!(steps.len(), 2);
        assert_eq!(
            shape(&steps[0], &ops),
            [(0, 0), (1, 1), (2, 2), (3, 3), (4, 4), (5, 4)]
        );
    }

    #[test]
    fn an_operator_with_two_parents_is_shown_once() {
        let ops = fixture();
        let step = &tree(&ops)[1];
        assert_eq!(
            shape(step, &ops),
            [(0, 0), (1, 1), (2, 2), (4, 3), (5, 4), (3, 2)]
        );
        let shared = step.lines.iter().find(|l| l.index == 10).unwrap();
        assert_eq!(shared.other_parents, [3]);
    }

    #[test]
    fn cycles_terminate_and_keep_every_operator() {
        let ops = [op(1, 0, &[]), op(1, 1, &[2]), op(1, 2, &[1])];
        let steps = tree(&ops);
        assert_eq!(shape(&steps[0], &ops), [(0, 0), (1, 0), (2, 1)]);
    }

    #[test]
    fn a_parent_outside_the_step_makes_a_root() {
        let ops = [op(2, 0, &[9]), op(2, 1, &[0])];
        let step = &tree(&ops)[0];
        assert_eq!(shape(step, &ops), [(0, 0), (1, 1)]);
        assert_eq!(step.lines[0].other_parents, [9]);
    }
}
