"""The same counts as `quietfail stats`, in plain Python, for a fair speed test."""
import json, pathlib, sys

calls = failed = repeats = 0
for path in pathlib.Path(sys.argv[1]).rglob("*.jsonl"):
    known, last, run = set(), None, 0
    with open(path, encoding="utf-8", errors="replace") as lines:
        for line in lines:
            try:
                entry = json.loads(line)
            except ValueError:
                continue
            if entry.get("type") not in ("user", "assistant") or entry.get("isMeta"):
                continue
            content = (entry.get("message") or {}).get("content")
            for block in content if isinstance(content, list) else []:
                if block.get("type") == "tool_use":
                    calls += 1
                    known.add(block["id"])
                    this = (block["name"], json.dumps(block["input"], sort_keys=True))
                    run = run + 1 if this == last else 1
                    repeats += run == 3
                    last = this
                elif block.get("type") == "tool_result" and block.get("is_error") and block["tool_use_id"] in known:
                    failed += 1
print(f"{calls} tool calls, {failed} failed, {repeats} repeated 3+ times")
