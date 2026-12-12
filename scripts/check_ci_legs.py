#!/usr/bin/env python3
"""The legs of the test jobs of ci.yml are whole. They are written by hand in the workflow, so that they start with
the run; a shard written with another count, or a guide file left out of the shards with no leg of its own, would
drop tests unseen. For each list of legs and each runner: the shards N/M are 1..M once each, each one selects what
its label says, a file the shards leave out (`apart`) has its legs (one with no `only`, or a pair `X`, `not (X)`), and
shards that leave the render tests out (`--profile no-render`) have a `render` leg beside them.

    python3 scripts/check_ci_legs.py
"""
import collections
import json
import pathlib
import re
import sys

WORKFLOW = pathlib.Path(__file__).resolve().parent.parent / ".github" / "workflows" / "ci.yml"


def problems(text):
    lists = re.findall(r"'(\[\n.*?\n *\])'", text, re.S)
    if len(lists) != 4:
        return [f"{len(lists)} lists of legs, not 4 (Rust and Python, with `whole` and without)"]
    found = []
    for raw in lists:
        shards, apart, files = collections.defaultdict(list), collections.defaultdict(set), collections.defaultdict(list)
        labels, no_render = collections.defaultdict(set), set()
        for leg in json.loads(raw):
            runner = leg["os"]
            labels[runner].add(leg["label"])
            if "--profile no-render" in leg.get("args", ""):
                no_render.add(runner)
            apart[runner].update(leg.get("apart", "").split())
            if "file" in leg:
                files[runner, leg["file"]].append(leg.get("only", ""))
            if not re.fullmatch(r"\d+/\d+", leg["label"]):
                continue
            own = leg["shard"] if "shard" in leg else leg["args"].rpartition("--partition hash:")[2]
            if own != leg["label"]:
                found.append(f'{runner} {leg["label"]}: selects {own!r}')
            shards[runner].append(tuple(map(int, leg["label"].split("/"))))
        for runner, got in shards.items():
            count = got[0][1]
            if sorted(got) != [(i, count) for i in range(1, count + 1)]:
                found.append(f"{runner}: shards {sorted(got)} are not 1/{count} to {count}/{count}")
        for runner in sorted(no_render):
            if "render" not in labels[runner]:
                found.append(f"{runner}: the shards leave the render tests out and no `render` leg runs them")
        for runner, names in apart.items():
            for name in sorted(names):
                only = files.get((runner, name), [])
                pair = len(only) == 2 and f"not ({only[0]})" in only or len(only) == 2 and f"not ({only[1]})" in only
                if only != [""] and not pair:
                    found.append(f"{runner}: {name} is left out of the shards and its legs select {only}")
    return found


if __name__ == "__main__":
    found = problems(WORKFLOW.read_text(encoding="utf-8"))
    for line in found:
        print(f"ci.yml: {line}", file=sys.stderr)
    sys.exit(1 if found else 0)
