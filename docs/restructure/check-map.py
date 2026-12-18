#!/usr/bin/env python3
"""Check the restructure maps against the documents at a commit.

  python3 docs/restructure/check-map.py [--fix] [commit]

For each map/<doc>.tsv it checks that the rows cover docs/<doc>.md at the
commit (default b7d8fa01) exactly once, and that no boundary between rows
with a different action or destination falls inside a sentence. With --fix,
a boundary inside a sentence moves so that the whole sentence goes to the
row with the more careful action (keep or question, then terse, then
move-language, then cut), and the row's first_words are refreshed.
"""
import csv, pathlib, re, subprocess, sys

HERE = pathlib.Path(__file__).resolve().parent
RANK = {"keep": 0, "question": 0, "terse": 1, "move-language": 2}
BLOCK = re.compile(r"^\s*(#|[-*+] |\d+\. |\||```|>|<!--)")
END = re.compile(r"""([.:!?|]|```|\*\*)["')\]*_`]*$""")


def rank(action):
    return RANK.get(action, 3)


def ends_cleanly(lines, end):
    """True when the text up to line `end` (1-based, inclusive) closes a sentence or block."""
    last = lines[end - 1].rstrip() if end >= 1 else ""
    nxt = lines[end] if end < len(lines) else ""
    if not last.strip() or not nxt.strip():
        return True
    if BLOCK.match(nxt):
        return True
    return bool(END.search(last))


def first_words(lines, start, end):
    for line in lines[start - 1:end]:
        if line.strip():
            return " ".join(line.split()[:8])
    return ""


def check(name, rows, lines, fix):
    problems = []
    expected = 1
    for row in rows:
        if int(row[0]) != expected:
            problems.append(f"{name}: row at {row[0]} should start at {expected}")
        expected = int(row[1]) + 1
    if expected - 1 != len(lines):
        problems.append(f"{name}: rows end at {expected - 1}, document has {len(lines)} lines")
    for i in range(len(rows) - 1):
        a, b = rows[i], rows[i + 1]
        if a[6] == b[6] and a[7] == b[7]:
            continue
        end = int(a[1])
        if ends_cleanly(lines, end):
            continue
        if not fix:
            problems.append(f"{name}: boundary after line {end} splits a sentence ({a[6]} | {b[6]})")
            continue
        if rank(b[6]) < rank(a[6]):
            # Give the sentence's start to the next row: move back to the last clean end.
            new_end = end - 1
            while new_end >= int(a[0]) and not ends_cleanly(lines, new_end):
                new_end -= 1
            if new_end < int(a[0]):
                problems.append(f"{name}: cannot fix boundary after {end}")
                continue
        else:
            new_end = end + 1
            while new_end < int(b[1]) and not ends_cleanly(lines, new_end):
                new_end += 1
            if new_end >= int(b[1]):
                problems.append(f"{name}: cannot fix boundary after {end}")
                continue
        a[1] = str(new_end)
        b[0] = str(new_end + 1)
        a[3] = first_words(lines, int(a[0]), new_end)
        b[3] = first_words(lines, new_end + 1, int(b[1]))
        print(f"{name}: moved boundary after line {end} to {new_end}")
    return problems


def main(argv):
    fix = "--fix" in argv
    args = [a for a in argv if a != "--fix"]
    commit = args[0] if args else "b7d8fa01"
    problems = []
    for path in sorted((HERE / "map").glob("*.tsv")):
        name = path.stem
        text = subprocess.run(["git", "show", f"{commit}:docs/{name}.md"],
                              capture_output=True, text=True, check=True).stdout
        lines = text.split("\n")[:-1]
        table = list(csv.reader(path.open(), delimiter="\t"))
        rows = table[1:]
        problems += check(name, rows, lines, fix)
        if fix:
            with path.open("w") as out:
                csv.writer(out, delimiter="\t", lineterminator="\n").writerows([table[0], *rows])
    for p in problems:
        print(p)
    return 1 if problems else 0


sys.exit(main(sys.argv[1:]))
