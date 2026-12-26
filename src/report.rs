//! Counts what happened: tool use, failures and repeats.
use crate::event::{Entry, Event};
use std::collections::HashMap;

#[derive(Debug, Default, PartialEq)]
pub struct ToolCount {
    pub calls: usize,
    pub failed: usize,
}

#[derive(Debug, Default)]
pub struct Stats {
    pub tools: HashMap<String, ToolCount>,
    pub repeats: usize,
}

impl Stats {
    pub fn from_entries(entries: &[Entry]) -> Stats {
        let mut stats = Stats::default();
        let mut tool_by_id: HashMap<&str, &str> = HashMap::new();
        let mut last: Option<(&str, &str)> = None;
        let mut run = 0;
        for entry in entries {
            match &entry.event {
                Event::ToolCall { id, tool, input } => {
                    stats.tools.entry(tool.clone()).or_default().calls += 1;
                    tool_by_id.insert(id, tool);
                    let this = (tool.as_str(), input.as_str());
                    run = if last == Some(this) { run + 1 } else { 1 };
                    if run == 3 {
                        stats.repeats += 1;
                    }
                    last = Some(this);
                }
                Event::ToolResult {
                    id, failed: true, ..
                } => {
                    if let Some(tool) = tool_by_id.get(id.as_str()) {
                        stats.tools.entry(tool.to_string()).or_default().failed += 1;
                    }
                }
                _ => {}
            }
        }
        stats
    }

    pub fn merge(mut self, other: Stats) -> Stats {
        for (tool, count) in other.tools {
            let mine = self.tools.entry(tool).or_default();
            mine.calls += count.calls;
            mine.failed += count.failed;
        }
        self.repeats += other.repeats;
        self
    }

    pub fn calls(&self) -> usize {
        let mut total = 0;
        for row in self.tools.values() {
            total += row.calls;
        }
        total
    }

    pub fn failed(&self) -> usize {
        let mut total = 0;
        for row in self.tools.values() {
            total += row.failed;
        }
        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(id: &str) -> Entry {
        let event = Event::ToolCall {
            id: id.into(),
            tool: "Bash".into(),
            input: "ls".into(),
        };
        Entry {
            time: String::new(),
            event,
        }
    }

    fn failure(id: &str) -> Entry {
        let event = Event::ToolResult {
            id: id.into(),
            failed: true,
            output: String::new(),
        };
        Entry {
            time: String::new(),
            event,
        }
    }

    #[test]
    fn counts_failures_and_repeats() {
        let stats = Stats::from_entries(&[call("1"), call("2"), failure("2"), call("3")]);
        assert_eq!(
            stats.tools["Bash"],
            ToolCount {
                calls: 3,
                failed: 1
            }
        );
        assert_eq!(stats.repeats, 1);
    }

    #[test]
    fn merging_adds_up() {
        let both = Stats::from_entries(&[call("1")])
            .merge(Stats::from_entries(&[call("1"), failure("1")]));
        assert_eq!((both.calls(), both.failed()), (2, 1));
    }
}
