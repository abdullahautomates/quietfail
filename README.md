# quietfail

**AI coding agents fail without telling you. quietfail finds it.**

A fast Rust command-line tool that reads your AI agent's logs and finds **quiet failures**: commands that printed an error but were reported as fine. The agent carries on as if they worked, and may tell you something that isn't true.

```
you     Find my notes about the garden project
agent   grep -r garden notes --include=*.md; echo done
result  zsh: no matches found: --include=*.md     <- the search never ran
agent   I couldn't find a garden project in your notes.
```

## What it found

I ran it on my own Claude Code logs in December 2026: 291 files, 787 MB.

<picture><source media="(prefers-color-scheme: dark)" srcset="assets/results-dark.svg"><img src="assets/results.svg" width="100%" alt="7,701 commands reported as fine, 302 flagged, 298 judged real errors, 23 clearly mattered. 20 of those 23 came from one zsh habit."></picture>

**298 of the 302 flags (98.7%) were judged to be real errors.** Scanning everything takes about 1 second.

**The surprise: 20 of the 23 that mattered had the same cause.** When a `*` pattern matches no file, zsh cancels the whole command. The search never runs, and the agent sees no results and decides there is nothing there.

The fix is one pair of quotes, or one zsh setting:

```
grep -r garden notes --include='*.md'     # quote the pattern
setopt nonomatch                          # or tell zsh to pass it through
```

## How it was checked

- **Every flag was judged.** Independent AI agents that didn't build the tool, and weren't shown its code, read all 302 with the surrounding log. 298 were real errors. The 4 false alarms were old errors inside a file the command had printed.
- **Misses were checked too.** Another agent read 100 random commands that were not flagged. It found 1 missed error and 1 unclear case.
- **The code was reviewed** by a separate agent. The main bugs it found were fixed. A few rarer error formats are still missed.
- **The counts were cross-checked** against a separate Python script, and the totals matched.

## Try it

You need [Rust](https://rustup.rs). This runs it on the made-up logs in this project:

```
cargo run --release -- --logs tests/fixtures quiet
```

Leave out `--logs tests/fixtures` to read your own logs in `~/.claude/projects`.

| Command | What it does |
|---|---|
| `quiet` | Finds commands that failed without anyone being told |
| `check` | Compares claims such as "all tests pass" with what the log shows |
| `stats` | Counts tool use, failures and repeated steps |
| `show FILE` | Prints one session as a timeline |

It only reads your logs. Nothing is changed or uploaded. The output can contain private text, so check it before you share it.

## How it works

```
log files --> events --> checks --> report
  files are shared out across every core
```

- **Fast:** 1.02 seconds for 792 MB, against 5.04 for a Python script doing the same counts (`stats`, 4-core Intel MacBook Pro, middle of 3 runs).
- **Matched by id:** each result is paired with the command that caused it, even when many run at once.
- **Careful:** an error only counts at the start of a line, so a sentence about an error isn't flagged.
- **Sturdy:** broken lines and unreadable files are skipped, not fatal.

## Limits

- These results come from one person's logs.
- It only knows the error messages it has been taught.
- `check` hasn't been measured for accuracy. "The log doesn't back this up" is not proof that the agent was wrong.
- It reads Claude Code logs only, and most rules are for macOS and zsh.

## Related tools

claimtrace, agent-receipts, veridict and agent-claim-verifier check agents' claims. agshell aims to prevent quiet failures by replacing the shell, and pipecheck looks for them in logs.
