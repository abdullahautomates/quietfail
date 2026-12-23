//! Turns one line of an agent log into simple events.
use serde_json::Value;
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Prompt {
        text: String,
    },
    Said {
        text: String,
    },
    ToolCall {
        id: String,
        tool: String,
        input: String,
    },
    ToolResult {
        id: String,
        failed: bool,
        output: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub time: String,
    pub event: Event,
}

impl fmt::Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let (label, text) = match &self.event {
            Event::Prompt { text } => ("prompt", text),
            Event::Said { text } => ("said", text),
            Event::ToolCall { tool, input, .. } => {
                return write!(f, "{}  call    {tool} {}", self.time, first_line(input));
            }
            Event::ToolResult {
                failed: true,
                output,
                ..
            } => ("FAILED", output),
            Event::ToolResult { output, .. } => ("result", output),
        };
        write!(f, "{}  {label:<7} {}", self.time, first_line(text))
    }
}

/// The first line of a text, cut to 100 characters.
fn first_line(text: &str) -> String {
    let line = text.lines().next().unwrap_or("");
    line.chars().take(100).collect()
}

/// One log line can hold several events, or none we care about.
pub fn parse_line(line: &str) -> Result<Vec<Entry>, serde_json::Error> {
    let v: Value = serde_json::from_str(line)?;
    let kind = v["type"].as_str().unwrap_or("");
    if !matches!(kind, "user" | "assistant") || v["isMeta"].as_bool() == Some(true) {
        return Ok(vec![]);
    }
    let time = v["timestamp"].as_str().unwrap_or("").to_string();
    let content = &v["message"]["content"];
    if let Some(text) = content.as_str() {
        let event = Event::Prompt {
            text: text.to_string(),
        };
        return Ok(vec![Entry { time, event }]);
    }
    let entries = content
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|block| to_event(kind, block))
        .map(|event| Entry {
            time: time.clone(),
            event,
        })
        .collect();
    Ok(entries)
}

fn to_event(kind: &str, block: &Value) -> Option<Event> {
    let text = |key: &str| block[key].as_str().unwrap_or("").to_string();
    match block["type"].as_str()? {
        "text" if kind == "assistant" => Some(Event::Said { text: text("text") }),
        "text" => Some(Event::Prompt { text: text("text") }),
        "tool_use" => Some(Event::ToolCall {
            id: text("id"),
            tool: text("name"),
            input: block["input"].to_string(),
        }),
        "tool_result" => Some(Event::ToolResult {
            id: text("tool_use_id"),
            failed: block["is_error"].as_bool().unwrap_or(false),
            output: result_text(&block["content"]),
        }),
        _ => None,
    }
}

/// A tool result is either plain text or a list of blocks.
fn result_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_tool_call() {
        let line = r#"{"type":"assistant","timestamp":"T1","message":{"content":[{"type":"tool_use","id":"a","name":"Bash","input":{"command":"ls"}}]}}"#;
        let got = parse_line(line).unwrap();
        let want = Event::ToolCall {
            id: "a".into(),
            tool: "Bash".into(),
            input: r#"{"command":"ls"}"#.into(),
        };
        assert_eq!(
            got,
            vec![Entry {
                time: "T1".into(),
                event: want
            }]
        );
    }

    #[test]
    fn prints_one_short_line() {
        let entry = Entry {
            time: "T1".into(),
            event: Event::Said {
                text: "Done.\nMore text".into(),
            },
        };
        assert_eq!(entry.to_string(), "T1  said    Done.");
    }

    #[test]
    fn missing_is_error_means_it_worked() {
        let line = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a","content":[{"type":"text","text":"ok"}]}]}}"#;
        let got = parse_line(line).unwrap();
        assert_eq!(
            got[0].event,
            Event::ToolResult {
                id: "a".into(),
                failed: false,
                output: "ok".into()
            }
        );
    }

    #[test]
    fn ignores_other_lines_and_reports_broken_ones() {
        assert!(parse_line(r#"{"type":"mode"}"#).unwrap().is_empty());
        assert!(parse_line("{half a line").is_err());
    }
}
