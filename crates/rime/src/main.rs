mod capture;
mod config;
mod render;
mod session;
mod store;

use clap::{Parser, Subcommand, ValueEnum};
use std::io::IsTerminal;
use std::process::ExitCode;
use store::Store;

/// Local-first Snowflake query profiler for the terminal.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Fetch a query's operator statistics from Snowflake and store them locally.
    Capture {
        query_id: String,
        /// Connection name from the Snowflake CLI config; defaults to its default connection.
        #[arg(long, short)]
        connection: Option<String>,
    },
    /// Print a captured query's operator tree without contacting Snowflake.
    Show {
        query_id: String,
        #[arg(long, short, value_enum, default_value_t = Format::Table)]
        format: Format,
    },
    /// List captured queries, newest first.
    List,
}

#[derive(Clone, ValueEnum)]
enum Format {
    Table,
    Json,
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rime: {e}");
            ExitCode::FAILURE
        }
    }
}

fn open_store() -> Result<Store, String> {
    let path = config::db_path().ok_or("no data directory: set RIME_DB or HOME")?;
    Store::open(&path)
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn run(command: Command) -> Result<(), String> {
    match command {
        Command::Capture {
            query_id,
            connection,
        } => {
            let query_id = query_id.to_ascii_lowercase();
            if !capture::valid_query_id(&query_id) {
                return Err(format!("'{query_id}' is not a Snowflake query ID"));
            }
            let conn = config::load(connection.as_deref())?;
            let account = conn.get("account").cloned().unwrap_or_default();
            let mut store = open_store()?;
            let at = now();
            let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
            let fetched = runtime.block_on(async {
                let log = |m: &str| eprintln!("{m}");
                let session =
                    session::Session::connect(&conn, &log, std::io::stdin().is_terminal()).await?;
                capture::fetch(&session, &query_id, at).await
            })?;
            for w in &fetched.warnings {
                eprintln!("warning: {w}");
            }
            store.save(&store::Capture {
                query_id: &query_id,
                account: &account,
                captured_at: at,
                operators: &fetched.operators,
                metadata: fetched.metadata.as_ref(),
            })?;
            eprintln!(
                "Captured {} operators of {query_id}; run `rime show {query_id}`.",
                fetched.operators.len()
            );
        }
        Command::Show { query_id, format } => {
            let query_id = query_id.to_ascii_lowercase();
            let captured = open_store()?.load(&query_id)?.ok_or(format!(
                "{query_id} is not captured; run `rime capture {query_id}` first"
            ))?;
            print!(
                "{}",
                match format {
                    Format::Table => render::show_table(&captured),
                    Format::Json => render::show_json(&captured),
                }
            );
        }
        Command::List => {
            let list = open_store()?.list()?;
            if list.is_empty() {
                eprintln!("No captured queries; run `rime capture <QUERY_ID>`.");
            } else {
                print!("{}", render::list_table(&list));
            }
        }
    }
    Ok(())
}
