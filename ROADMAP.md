# Rime roadmap

Complete each milestone's exit criteria before starting the next one.

**Status:** Milestone 0 has not started; the workspace and CLI skeleton exist.

## Milestone 0: capture one query and show its operator tree

**Goal:** prove that Rime can fetch a query profile through the Snowflake SQL API, store it in SQLite and print it with no network.

Tasks:

- Read connections from `~/.config/snowflake/config.toml` and support key pair (JWT) authentication first, as flurry does.
- Fetch operators with `GET_QUERY_OPERATOR_STATS`, binding the query ID and selecting `QUERY_ID`, `STEP_ID`, `OPERATOR_ID`, `PARENT_OPERATORS`, `OPERATOR_TYPE`, `OPERATOR_STATISTICS`, `EXECUTION_TIME_BREAKDOWN` and `OPERATOR_ATTRIBUTES`.
- Fetch query metadata from `SNOWFLAKE.ACCOUNT_USAGE.QUERY_HISTORY`: text, warehouse and size, start time, elapsed time, bytes scanned, partitions scanned and total, and spill.
- Decide how to handle a query newer than the `ACCOUNT_USAGE` latency of up to 45 minutes: retry later, or store operators now and metadata later.
- Parse the VARIANT columns into `rime-profile` types and keep the raw JSON for keys Rime does not model.
- Build the operator tree per step from `PARENT_OPERATORS`, with a visited set so an operator with several parents is shown once and cycles cannot loop.
- Store one row per query and one per operator in SQLite, with `captured_at` and the source of each part, in one transaction.
- Implement `rime capture`, `rime show` with `table` and `json` output, and `rime list`.
- Report distinct errors for a query that is not found, not visible to the role, older than 14 days, or still running.
- Add a synthetic operator stats fixture and unit tests for parsing and tree building.

**Exit criteria:** after one `rime capture` of a real query, `rime show` works with the network off, and its rows and time shares match the Snowsight query profile.

## Later milestones

- **M1:** diagnostics with configurable thresholds for join explosion, spill, pruning and queuing.
- **M2:** compare two runs of the same `QUERY_PARAMETERIZED_HASH` operator by operator.
- **M3:** Vim-friendly TUI and `rime regressions --since 7d` for recurring queries whose median time grew.
