# Contributing to Rime

Read the [README](README.md) for scope and the [Roadmap](ROADMAP.md) before a substantial change.

## Development setup

```bash
cargo build --workspace
cargo run -p rime -- <args>
```

To try `show` and `list` offline, set `RIME_DB` to a scratch file and load [the synthetic fixture](fixtures/operator_stats.json) into its `operator` table.

Quality gates, all of which must pass before a commit and in CI:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Architecture boundaries

- `rime-profile`: pure profile model, tree building and diagnostics; no I/O, storage or Snowflake imports.
- `rime`: the CLI, Snowflake session and SQLite store.

## Invariants

1. **Read-only:** never execute DDL, DCL or DML against Snowflake.
2. **Explicit network access:** only `capture` contacts Snowflake.
3. **No secrets at rest:** never store passwords, keys or tokens in SQLite or exports.
4. **Least privilege:** do not require `ACCOUNTADMIN`; report a query the role cannot see as not visible, not as missing.
5. **Provenance:** keep raw JSON, source and capture time for every stored row.
6. **Synthetic fixtures only:** no real query text, account names or identifiers in tests or examples.
7. **Safe SQL:** bind values; where Snowflake takes no bind, check the value's exact format before it goes into SQL.

## TUI keys

The TUI follows [flurry's Vim-friendly key rules](https://github.com/cricri777/flurry/blob/main/CONTRIBUTING.md#vim-friendly-tui).
