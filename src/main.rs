use anyhow::Result;
use clap::{Parser, Subcommand};
use quietfail::session::load;
use std::path::PathBuf;

/// Finds what your AI agents got wrong without telling you.
#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Print one session as a timeline
    Show { file: PathBuf },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Show { file } => {
            for entry in load(&file)?.entries {
                println!("{entry}");
            }
        }
    }
    Ok(())
}
