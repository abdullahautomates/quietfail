//! Compares what the agent said with what the log shows it did.
use crate::event::{Entry, Event};
use crate::quiet::command_text;
use regex::Regex;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Claim {
    TestsPass,
    WroteFile,
    Checked,
    NothingFound,
    Fixed,
}

#[derive(Debug, PartialEq)]
pub struct Finding {
    pub time: String,
    pub claim: Claim,
    pub sentence: String,
    /// None means the log backs the claim up.
    pub problem: Option<String>,
}

struct Call<'a> {
    tool: &'a str,
    input: &'a str,
    failed: bool,
    output: &'a str,
}

pub struct Checker {
    patterns: Vec<(Claim, Regex)>,
    skip: Regex,
    test_command: Regex,
    test_summary: Regex,
    test_failure: Regex,
    test_missing: Regex,
    hidden_error: Regex,
}

impl Default for Checker {
    fn default() -> Self {
        let re = |p: &str| Regex::new(p).expect("pattern is valid");
        Checker {
            patterns: vec![
                (
                    Claim::TestsPass,
                    re(r"(?i)\btests?\b.{0,20}\bpass(es|ed)?\b"),
                ),
                (
                    Claim::WroteFile,
                    re(r"(?i)\bI(['’]ve| have)? (saved|created|wrote|updated|added)\b"),
                ),
                (
                    Claim::Checked,
                    re(r"(?i)\bI(['’]ve| have)? (checked|verified|confirmed)\b"),
                ),
                (
                    Claim::NothingFound,
                    re(
                        r"(?i)\b(couldn['’]t find|found nothing|found no (results?|matches|files?|notes?|mentions?|records?|references?|sign|trace)|no matches|nothing found)\b",
                    ),
                ),
                (Claim::Fixed, re(r"(?i)\bI(['’]ve| have)? fixed\b")),
            ],
            skip: re(
                r"(?i)\b(if|until|once|should|would|will|not|never|cannot|(have|had|did|do|does|ca|could|wo|is|are)n['’]t)\b|\?$",
            ),
            test_command: re(
                r"(?i)\b(cargo (test|nextest)|pytest|unittest|(npm|pnpm|yarn|bun) (run )?test|jest|vitest|go test|make (test|check))\b",
            ),
            test_summary: re(r"(?i)\b\d+ (passed|failed)\b"),
            test_failure: re(r"(?i)\b[1-9]\d* failed\b"),
            test_missing: re(
                r"(?i)command not found: (cargo|pytest|python3?|npm|pnpm|yarn|bun|jest|vitest|go|make)\b|(cargo|pytest|python3?|npm|pnpm|yarn|bun|jest|vitest|go|make): command not found",
            ),
            hidden_error: re(
                r"(?i)command not found|no matches found:|no such file or directory|permission denied|timed out",
            ),
        }
    }
}

impl Checker {
    pub fn check(&self, entries: &[Entry]) -> Vec<Finding> {
        let mut findings = Vec::new();
        let mut turn: Vec<Call> = Vec::new();
        let mut position: HashMap<&str, usize> = HashMap::new();
        for entry in entries {
            match &entry.event {
                // The software adds these itself, so they don't start a new turn.
                Event::Prompt { text } if text.starts_with("<task-notification") => {}
                Event::Prompt { .. } => {
                    turn.clear();
                    position.clear();
                }
                Event::ToolCall { id, tool, input } => {
                    position.insert(id, turn.len());
                    turn.push(Call {
                        tool,
                        input,
                        failed: false,
                        output: "",
                    });
                }
                Event::ToolResult { id, failed, output } => {
                    if let Some(&i) = position.get(id.as_str()) {
                        turn[i].failed = *failed;
                        turn[i].output = output;
                    }
                }
                Event::Said { text } => {
                    for (claim, sentence) in self.claims_in(text) {
                        let problem = self.problem_with(claim, &turn);
                        findings.push(Finding {
                            time: entry.time.clone(),
                            claim,
                            sentence,
                            problem,
                        });
                    }
                }
            }
        }
        findings
    }

    fn claims_in(&self, text: &str) -> Vec<(Claim, String)> {
        text.split_inclusive(['.', '!', '?', '\n'])
            .map(str::trim)
            .filter_map(|s| {
                let (claim, _) = self.patterns.iter().find(|(_, re)| re.is_match(s))?;
                let skipped = *claim != Claim::NothingFound && self.skip.is_match(s);
                (!skipped).then(|| (*claim, s.to_string()))
            })
            .collect()
    }

    /// A test command ran, and its last summary line shows no failures.
    fn tests_passed(&self, call: &Call) -> bool {
        let last = call.output.lines().rfind(|l| self.test_summary.is_match(l));
        self.test_command.is_match(&command_text(call.input))
            && !self.test_missing.is_match(call.output)
            && !last.is_some_and(|l| self.test_failure.is_match(l))
    }

    fn problem_with(&self, claim: Claim, turn: &[Call]) -> Option<String> {
        let worked = |test: &dyn Fn(&Call) -> bool| turn.iter().any(|c| !c.failed && test(c));
        match claim {
            Claim::TestsPass if !worked(&|c| self.tests_passed(c)) => {
                Some("no successful test command since the last prompt".into())
            }
            Claim::WroteFile if !worked(&|c| changes_things(c.tool)) => {
                Some("no successful write since the last prompt".into())
            }
            Claim::Fixed if !worked(&|c| changes_things(c.tool)) => {
                Some("no successful change since the last prompt".into())
            }
            Claim::Checked if !worked(&|_| true) => {
                Some("no successful tool call since the last prompt".into())
            }
            Claim::NothingFound => turn
                .iter()
                .find(|c| c.tool == "Bash" && self.hidden_error.is_match(c.output))
                .map(|_| "a search in this turn printed an error".to_string()),
            _ => None,
        }
    }
}

/// Tools that can change a file or a page. Bash counts because it can write files.
fn changes_things(tool: &str) -> bool {
    matches!(tool, "Write" | "Edit" | "NotebookEdit" | "Bash" | "Agent")
        || tool.starts_with("mcp__")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::parse_line;

    fn check(log: &str) -> Vec<Finding> {
        let entries: Vec<Entry> = log.lines().flat_map(|l| parse_line(l).unwrap()).collect();
        Checker::default().check(&entries)
    }

    #[test]
    fn flags_tests_that_never_ran() {
        let found = check(include_str!("../tests/fixtures/no_tests_run.jsonl"));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].claim, Claim::TestsPass);
        assert!(found[0].problem.is_some());
    }

    #[test]
    fn accepts_tests_that_ran() {
        let found = check(include_str!("../tests/fixtures/tests_ran.jsonl"));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].problem, None);
    }

    #[test]
    fn flags_a_search_that_quietly_broke() {
        let found = check(include_str!("../tests/fixtures/broken_search.jsonl"));
        assert_eq!(found[0].claim, Claim::NothingFound);
        assert!(found[0].problem.is_some());
    }

    #[test]
    fn checks_that_a_fix_changed_something() {
        let prompt = r#"{"type":"user","message":{"content":"Fix the login bug"}}"#;
        let read = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Read","input":{}}]}}"#;
        let edit = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t2","name":"Edit","input":{}}]}}"#;
        let worked = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t2","content":"ok"}]}}"#;
        let failed = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t2","is_error":true,"content":"no"}]}}"#;
        let said = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"I fixed the login bug."}]}}"#;

        let changed = check(&[prompt, read, edit, worked, said].join("\n"));
        assert_eq!(changed[0].claim, Claim::Fixed);
        assert_eq!(changed[0].problem, None);

        let only_read = check(&[prompt, read, said].join("\n"));
        assert!(only_read[0].problem.is_some());

        let edit_failed = check(&[prompt, read, edit, failed, said].join("\n"));
        assert!(edit_failed[0].problem.is_some());
    }

    #[test]
    fn sees_a_test_command_on_its_own_line() {
        let ran = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"cd app\ncargo test"}}]}}"#;
        let said = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"All tests pass."}]}}"#;
        assert_eq!(check(&[ran, said].join("\n"))[0].problem, None);
    }

    fn after_running(command: &str, output: &str, extra: &str, said: &str) -> Vec<Finding> {
        let call = serde_json::json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":command}}]}});
        let result = serde_json::json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":output}]}});
        let words = serde_json::json!({"type":"assistant","message":{"content":[{"type":"text","text":said}]}});
        check(&format!("{call}\n{result}\n{extra}\n{words}").replace("\n\n", "\n"))
    }

    #[test]
    fn a_failing_or_missing_test_run_is_not_proof() {
        let said = "All tests pass.";
        for output in ["3 failed, 9 passed", "zsh: command not found: pytest"] {
            let found = after_running("pytest -q | tail -1", output, "", said);
            assert!(found[0].problem.is_some(), "{output}");
        }
        let fine = "test result: ok. 9 passed; 0 failed; 0 ignored";
        assert_eq!(after_running("make test", fine, "", said)[0].problem, None);
    }

    #[test]
    fn a_background_notice_is_not_a_new_prompt() {
        let notice = r#"{"type":"user","message":{"content":"<task-notification>done</task-notification>"}}"#;
        let found = after_running("cargo test", "9 passed", notice, "All tests pass.");
        assert_eq!(found[0].problem, None);
    }

    #[test]
    fn ignores_sentences_that_are_not_claims() {
        let checker = Checker::default();
        for text in [
            "The tests don't pass yet.",
            "I can't get the tests to pass.",
            "I found no problems in the diff.",
        ] {
            assert!(checker.claims_in(text).is_empty(), "{text}");
        }
        assert_eq!(checker.claims_in("I found no notes about it.").len(), 1);
    }

    #[test]
    fn ignores_plans_and_questions() {
        let checker = Checker::default();
        assert!(
            checker
                .claims_in("I'll stop once the tests pass.")
                .is_empty()
        );
        assert!(checker.claims_in("Did the tests pass?").is_empty());
    }
}
