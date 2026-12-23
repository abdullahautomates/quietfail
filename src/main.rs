use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use quietfail::quiet::{Detector, Kind};
use quietfail::session::{find_logs, load};
use std::collections::HashMap;
use std::path::PathBuf;

/// Finds what your AI agents got wrong without telling you.
#[derive(Parser)]
struct Cli {
    /// Folder of agent logs (default: ~/.claude/projects)
    #[arg(long, global = true)]
    logs: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Print one session as a timeline
    Show { file: PathBuf },
    /// List commands that printed an error but were reported as fine
    Quiet {
        /// List the commands that were NOT flagged, to check for misses
        #[arg(long)]
        unflagged: bool,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    if let Command::Show { file } = &cli.command {
        for entry in load(file)?.entries {
            println!("{entry}");
        }
        return Ok(());
    }
    let root = match cli.logs {
        Some(path) => path,
        None => PathBuf::from(std::env::var("HOME").context("HOME is not set")?)
            .join(".claude/projects"),
    };
    let files = find_logs(&root);
    anyhow::ensure!(!files.is_empty(), "no .jsonl logs in {}", root.display());
    match cli.command {
        Command::Show { .. } => Ok(()), // handled above
        Command::Quiet { unflagged } => quiet(&files, unflagged),
    }
}

fn quiet(files: &[PathBuf], unflagged: bool) -> Result<()> {
    let detector = Detector::default();
    let sessions: Vec<_> = files
        .iter()
        .map(|path| load(path).map(|s| detector.scan(&s.entries)))
        .collect::<Result<_>>()?;
    let mut kinds: HashMap<Kind, usize> = HashMap::new();
    let mut total = 0;
    for r in sessions.iter().flatten() {
        total += 1;
        let command = r.command.replace(['\n', '\t'], " ");
        match &r.error {
            Some((kind, error)) => {
                *kinds.entry(*kind).or_default() += 1;
                if !unflagged {
                    println!("{}\t{kind:?}\t{error}\t{command}", r.time);
                }
            }
            None if unflagged => println!(
                "{}\t{command}\t{}",
                r.time,
                r.output.replace(['\n', '\t'], " ")
            ),
            None => {}
        }
    }
    // The summary goes to stderr, so the list can be saved or sorted on its own.
    let quiet: usize = kinds.values().sum();
    eprintln!("{total} commands reported as fine, {quiet} of them printed an error");
    let mut kinds: Vec<_> = kinds.into_iter().collect();
    kinds.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    for (kind, n) in kinds {
        eprintln!("{n:>5}  {kind:?}");
    }
    Ok(())
}
