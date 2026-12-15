use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};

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
        /// Connection name from ~/.config/snowflake/config.toml.
        #[arg(long, short)]
        connection: Option<String>,
    },
    /// Print a captured query's operator tree without contacting Snowflake.
    Show {
        query_id: String,
        #[arg(long, short, value_enum, default_value_t = Format::Table)]
        format: Format,
    },
    /// List captured queries.
    List,
}

#[derive(Clone, ValueEnum)]
enum Format {
    Table,
    Json,
}

fn main() -> ExitCode {
    let name = match Cli::parse().command {
        Command::Capture { .. } => "capture",
        Command::Show { .. } => "show",
        Command::List => "list",
    };
    eprintln!("rime {name}: not implemented yet, see ROADMAP.md milestone 0");
    ExitCode::from(2)
}
