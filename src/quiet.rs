//! Finds quiet failures: commands that printed an error but were reported as fine.
use crate::event::{Entry, Event};
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    NoFilesMatched,
    CommandMissing,
    FileMissing,
    PythonCrash,
    NotPermitted,
    GitFailed,
    TimedOut,
}

/// One shell command that was reported as successful.
#[derive(Debug, PartialEq)]
pub struct Reported {
    pub time: String,
    pub command: String,
    pub output: String,
    /// What went wrong, if the output shows an error.
    pub error: Option<(Kind, String)>,
}

pub struct Detector {
    rules: Vec<(Kind, Regex)>,
}

impl Default for Detector {
    fn default() -> Self {
        // (?m) makes ^ mean "start of any line", so an error quoted mid-sentence doesn't count.
        let shell = r"(?m)^(\(eval\):\d+: |(/bin/)?(zsh|bash|sh): (line \d+: )?)";
        let re = |p: String| Regex::new(&p).expect("pattern is valid");
        Detector {
            rules: vec![
                (Kind::NoFilesMatched, re(format!("{shell}no matches found: .*"))),
                (Kind::CommandMissing, re(format!("{shell}(command not found.*|.*: command not found)"))),
                (Kind::FileMissing, re(r"(?m)^(ls|cat|cp|mv|rm|du|sed|head|tail|grep|ugrep: warning|find|cd|\(eval\):(cd:)?\d+): .*[Nn]o such file or directory.*".into())),
                (Kind::PythonCrash, re(r"(?m)^(Traceback \(most recent call last\)|(ModuleNotFound|Import|Syntax|Name|Key|Value|FileNotFound)Error: .*)".into())),
(Kind::NotPermitted, re(r"(?m)^(rm|cp|mv|chmod|touch|mkdir|cat|ls|\(eval\):\d+): .*(Operation not permitted|[Pp]ermission denied).*".into())),
(Kind::GitFailed, re(r"(?m)^fatal: .*".into())),
(Kind::TimedOut, re(r"(?m)^(cat|cp|ls|head|tail|sed|grep|ugrep: warning|curl): .*[Tt]imed out.*".into())),
            ],
        }
    }
}

impl Detector {
    pub fn scan(&self, entries: &[Entry]) -> Vec<Reported> {
        let mut commands: HashMap<&str, &str> = HashMap::new();
        let mut reported = Vec::new();
        for entry in entries {
            match &entry.event {
                Event::ToolCall { id, tool, input } if tool == "Bash" => {
                    commands.insert(id, input);
                }
                Event::ToolResult {
                    id,
                    failed: false,
                    output,
                } => {
                    let Some(input) = commands.get(id.as_str()) else {
                        continue;
                    };
                    reported.push(Reported {
                        time: entry.time.clone(),
                        command: command_text(input),
                        output: output.clone(),
                        error: self.error_in(output),
                    });
                }
                _ => {}
            }
        }
        reported
    }

    pub fn error_in(&self, output: &str) -> Option<(Kind, String)> {
        self.rules
            .iter()
            .find_map(|(kind, re)| re.find(output).map(|m| (*kind, m.as_str().to_string())))
    }
}

/// The log stores a command as JSON: {"command":"ls"}. This pulls out `ls`.
pub(crate) fn command_text(input: &str) -> String {
    serde_json::from_str::<Value>(input)
        .ok()
        .and_then(|v| v["command"].as_str().map(String::from))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::parse_line;

    #[test]
    fn catches_a_search_that_quietly_broke() {
        let log = include_str!("../tests/fixtures/broken_search.jsonl");
        let entries: Vec<Entry> = log.lines().flat_map(|l| parse_line(l).unwrap()).collect();
        let found = Detector::default().scan(&entries);
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].command,
            "grep -r garden notes --include=*.md; echo done"
        );
        assert_eq!(found[0].error.as_ref().unwrap().0, Kind::NoFilesMatched);
    }

    #[test]
    fn knows_each_kind_of_error() {
        let kind = |text: &str| Detector::default().error_in(text).map(|(kind, _)| kind);
        assert_eq!(
            kind("(eval):1: command not found: timeout"),
            Some(Kind::CommandMissing)
        );
        assert_eq!(
            kind("bash: line 1: rg: command not found"),
            Some(Kind::CommandMissing)
        );
        assert_eq!(
            kind("ok\ncat: a.txt: No such file or directory"),
            Some(Kind::FileMissing)
        );
        assert_eq!(
            kind("Traceback (most recent call last):\n  File"),
            Some(Kind::PythonCrash)
        );
    }

    #[test]
    fn catches_a_blocked_command() {
        let found = Detector::default().error_in("rm: secret.txt: Operation not permitted");
        assert_eq!(found.unwrap().0, Kind::NotPermitted);
    }

    #[test]
    fn catches_errors_the_first_version_missed() {
        let kind = |text: &str| Detector::default().error_in(text).map(|(kind, _)| kind);
        assert_eq!(
            kind("cat: budget.txt: Permission denied"),
            Some(Kind::NotPermitted)
        );
        assert_eq!(
            kind("(eval):4: permission denied: run.sh"),
            Some(Kind::NotPermitted)
        );
        assert_eq!(
            kind("(eval):2: no such file or directory: bin/tool"),
            Some(Kind::FileMissing)
        );
        assert_eq!(
            kind("ugrep: warning: a.md: No such file or directory"),
            Some(Kind::FileMissing)
        );
        assert_eq!(
            kind("ModuleNotFoundError: No module named 'pizza'"),
            Some(Kind::PythonCrash)
        );
        assert_eq!(kind("fatal: not a git repository"), Some(Kind::GitFailed));
        assert_eq!(
            kind("cat: notes.md: Operation timed out"),
            Some(Kind::TimedOut)
        );
        assert_eq!(kind("my notes: what 'Permission denied' means"), None);
    }

    #[test]
    fn leaves_normal_output_alone() {
        let detector = Detector::default();
        assert_eq!(detector.error_in("12 passed"), None);
        assert_eq!(
            detector.error_in("notes.md: how to fix 'command not found'"),
            None
        );
    }
}
