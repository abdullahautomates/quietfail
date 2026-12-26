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
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| entry.into_path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .collect()
}

pub fn load(path: &Path) -> Result<Session> {
    let file = File::open(path).with_context(|| format!("could not open {}", path.display()))?;
    let mut entries = Vec::new();
    let mut bad_lines = 0;
    // Split on bytes, not text, so one broken character can't stop the whole file.
    for line in BufReader::new(file).split(b'\n') {
        let line = line.with_context(|| format!("could not read {}", path.display()))?;
        match parse_line(&String::from_utf8_lossy(&line)) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_broken_line_does_not_lose_the_rest() {
        let path = std::env::temp_dir().join(format!("quietfail-{}.jsonl", std::process::id()));
        let good = r#"{"type":"user","message":{"content":"hi"}}"#;
        let mut bytes = b"\xff not text\n".to_vec();
        bytes.extend_from_slice(good.as_bytes());
        std::fs::write(&path, bytes).unwrap();
        let session = load(&path);
        std::fs::remove_file(&path).unwrap();
        let session = session.unwrap();
        assert_eq!((session.entries.len(), session.bad_lines), (1, 1));
    }
}
