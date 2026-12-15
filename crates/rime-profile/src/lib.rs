//! Pure query profile model: no I/O, storage or Snowflake imports.

/// One row of `GET_QUERY_OPERATOR_STATS`, keyed by step and operator.
#[derive(Debug, Clone, PartialEq)]
pub struct Operator {
    pub step_id: u32,
    pub operator_id: u32,
    pub parent_ids: Vec<u32>,
    pub operator_type: String,
    pub stats: OperatorStats,
}

/// Typed subset of `OPERATOR_STATISTICS` and `EXECUTION_TIME_BREAKDOWN`; `None` means Snowflake did not report it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OperatorStats {
    pub input_rows: Option<u64>,
    pub output_rows: Option<u64>,
    pub overall_percentage: Option<f64>,
    pub bytes_spilled_local: Option<u64>,
    pub bytes_spilled_remote: Option<u64>,
    pub partitions_scanned: Option<u64>,
    pub partitions_total: Option<u64>,
}

/// All operators of one query.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub query_id: String,
    pub operators: Vec<Operator>,
}
