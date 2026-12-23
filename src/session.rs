//! Finds log files and loads them.
use crate::event::{Entry, parse_line};
use anyhow::{Context, Result};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Debug)]
pub struct Session {
    pub path: PathBuf,
    pub entries: Vec<Entry>,
    pub bad_lines: usize,
}

pub fn find_logs(root: &Path) -> Vec<PathBuf> {
    WalkDir::new(root)
        .into_iter()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.into_path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .collect()
}

pub fn load(path: &Path) -> Result<Session> {
    let file = File::open(path).with_context(|| format!("could not open {}", path.display()))?;
    let mut entries = Vec::new();
    let mut bad_lines = 0;
    for line in BufReader::new(file).lines() {
        let line = line.with_context(|| format!("could not read {}", path.display()))?;
        match parse_line(&line) {
            Ok(found) => entries.extend(found),
            Err(_) => bad_lines += 1, // a live session can end in half a line
        }
    }
    Ok(Session {
        path: path.to_path_buf(),
        entries,
        bad_lines,
    })
}
