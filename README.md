# Rime

> A local-first Snowflake query profiler for your terminal.

> [!WARNING]
> Nothing works yet: the plan is in the [Roadmap](ROADMAP.md).

Rime fetches a query's operator statistics from Snowflake, stores them in SQLite and shows the operator tree offline, so you can read, diagnose and compare query profiles without opening Snowsight.

**Principle: read-only, local-first, offline-capable.** Rime never executes DDL, DCL or DML.

## Why Rime?

Snowsight's query profile only lives in the browser, disappears after 14 days and cannot compare two runs. Rime answers:

- Which operator takes the time in this query, and how many rows does it read and produce?
- Does it spill to disk, scan almost every micro-partition, or explode rows in a join?
- Why is today's run of this query slower than last week's?

## Planned commands

```text
rime capture <QUERY_ID> [--connection NAME]   # the only command that contacts Snowflake
rime show <QUERY_ID> [--format table|json]    # operator tree from the local store
rime list                                     # captured queries
```

## Rules

- Only `capture` contacts Snowflake; every other command works offline.
- Connections come from `~/.config/snowflake/config.toml`, the file [flurry](https://github.com/cricri777/flurry) and the Snowflake CLI use; Rime stores no secrets.
- Captures keep the raw Snowflake JSON next to the typed fields, with the capture time and source.
- Query text can hold sensitive values: treat the local database and exports as sensitive.
- No telemetry.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).
