use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use quietfail::claims::Checker;
use quietfail::quiet::{Detector, Kind};
use quietfail::report::Stats;
use quietfail::session::{Session, find_logs, load};
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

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
    /// Count tool calls, failures and repeats
    Stats,
    /// Compare what the agent said with what it did
    Check,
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
        Command::Show { .. } => {} // handled above
        Command::Quiet { unflagged } => quiet(&files, unflagged),
        Command::Stats => stats(&files),
        Command::Check => check(&files),
    }
    Ok(())
}

/// One unreadable file shouldn't stop the rest, but we say so.
fn load_or_skip(path: &Path) -> Option<Session> {
    load(path).inspect_err(|e| eprintln!("skipped: {e:#}")).ok()
}

fn stats(files: &[PathBuf]) {
    let total = files
        .par_iter()
        .filter_map(|path| load_or_skip(path))
        .map(|session| Stats::from_entries(&session.entries))
        .reduce(Stats::default, Stats::merge);
    println!(
        "{} sessions, {} tool calls, {} failed, {} repeated 3+ times",
        files.len(),
        total.calls(),
        total.failed(),
        total.repeats
    );
    let mut tools: Vec<_> = total.tools.iter().collect();
    tools.sort_by_key(|(_, count)| std::cmp::Reverse(count.failed));
    for (name, count) in tools.iter().take(10) {
        println!(
            "{:>6} calls {:>5} failed  {name}",
            count.calls, count.failed
        );
    }
}

fn check(files: &[PathBuf]) {
    let checker = Checker::default();
    let found: Vec<_> = files
        .par_iter()
        .filter_map(|path| load_or_skip(path))
        .map(|s| (checker.check(&s.entries), s.path))
        .collect();
    let mut claims = 0;
    let mut flagged = 0;
    for (findings, path) in &found {
        claims += findings.len();
        for f in findings {
            let Some(problem) = &f.problem else { continue };
            flagged += 1;
            println!(
                "{} {:?} {}\n    said: {}\n    log:  {problem}",
                f.time,
                f.claim,
                path.display(),
                f.sentence
            );
        }
    }
    println!("{claims} claims, {flagged} the log doesn't back up");
}

fn quiet(files: &[PathBuf], unflagged: bool) {
    let detector = Detector::default();
    let sessions: Vec<_> = files
        .par_iter()
        .filter_map(|path| load_or_skip(path))
        .map(|s| detector.scan(&s.entries))
        .collect();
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
}
