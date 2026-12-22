# Rime

> A local-first Snowflake query profiler for your terminal.

> [!WARNING]
> Early work: milestone 0 of the [Roadmap](ROADMAP.md) is in progress and everything may change.

Rime fetches a query's operator statistics from Snowflake, stores them in SQLite and shows the operator tree offline, so you can read, diagnose and compare query profiles without opening Snowsight.

**Principle: read-only, local-first, offline-capable.** Rime never executes DDL, DCL or DML.

## Why Rime?

Snowsight's query profile only lives in the browser, disappears after 14 days and cannot compare two runs. Rime answers:

- Which operator takes the time in this query, and how many rows does it read and produce?
- Does it spill to disk, scan almost every micro-partition, or explode rows in a join?
- Why is today's run of this query slower than last week's?

## Commands

```text
rime capture <QUERY_ID> [--connection NAME]   # the only command that contacts Snowflake
rime show <QUERY_ID> [--format table|json]    # operator tree from the local store
rime list                                     # captured queries, newest first
```

`capture` runs two `SELECT` statements on the connection's warehouse:

- `GET_QUERY_OPERATOR_STATS` for the operators; Snowflake keeps them 14 days for completed queries, and the role needs `OPERATE` or `MONITOR` on the query's warehouse.
- `SNOWFLAKE.ACCOUNT_USAGE.QUERY_HISTORY` for the text, warehouse, timing, pruning and spill; it lags up to 45 minutes, so a recent query gets its metadata on a later `capture`, which keeps the metadata it already has.

The database is `$XDG_DATA_HOME/rime/rime.sqlite`, or the path in `RIME_DB`.

## Rules

- Only `capture` contacts Snowflake; every other command works offline.
- Connections come from `~/.config/snowflake/config.toml`, the file [flurry](https://github.com/cricri777/flurry) and the Snowflake CLI use; Rime stores no secrets.
- Captures keep the raw Snowflake JSON next to the typed fields, with the capture time and source.
- Query text can hold sensitive values: treat the local database and exports as sensitive.
- No telemetry.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).
