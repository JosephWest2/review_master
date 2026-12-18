#!/usr/bin/env python3
"""List the checkable facts in a set of Markdown files, or compare two sets.

  docs-facts.py before.md ... -- after.md ...

prints every fact found before and not after. A fact is a heading, a decision
id (D1..D99), a code span, a number with a unit, or a table row's first cell.
A restructure PR lists each missing fact with the reason it was cut.
"""
import re, sys, pathlib, collections

UNIT = r"(?:ms|s|seconds?|minutes?|MiB|KiB|GiB|MB|KB|GB|bytes?|lines?|files?|entries|paths|pixels|%|px|scalars|pairs|jumps)"
PATTERNS = {
    "heading": re.compile(r"^#{1,6} +(.+?) *$", re.M),
    "decision": re.compile(r"\bD\d{1,2}\b"),
    "code": re.compile(r"`([^`\n]+)`"),
    "number": re.compile(r"\b\d[\d,.]*\s?" + UNIT + r"\b"),
    "row": re.compile(r"^\| *([^|\n]+?) *\|", re.M),
}

def facts(paths):
    found = collections.Counter()
    for p in paths:
        text = pathlib.Path(p).read_text()
        prose = re.sub(r"```mermaid.*?```", "", text, flags=re.S)
        for kind, pat in PATTERNS.items():
            for m in pat.findall(prose):
                value = re.sub(r"\s+", " ", m.strip())
                if kind == "row" and set(value) <= set("-: "):
                    continue
                found[(kind, value)] += 1
    return found

def main(argv):
    if "--" not in argv:
        for (kind, value), n in sorted(facts(argv).items()):
            print(f"{kind}\t{n}\t{value}")
        return 0
    i = argv.index("--")
    before, after = facts(argv[:i]), facts(argv[i + 1:])
    missing = sorted(k for k in before if k not in after)
    for kind, value in missing:
        print(f"{kind}\t{value}")
    print(f"{len(missing)} of {len(before)} facts missing", file=sys.stderr)
    return 1 if missing else 0

sys.exit(main(sys.argv[1:]))
