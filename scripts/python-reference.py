"""Update the offline source from an unpacked CPython v3.14.10 (Pygments 2.21.0)."""

from hashlib import sha256
import json
from pathlib import Path
import sys

from pygments import lex
from pygments.lexers import CLexer, PythonLexer
from pygments.token import Comment, Keyword, Literal, Name, Operator

root = Path(sys.argv[1])
output = Path("client/src/reference")


def read(path, digest):
    data = (root / path).read_bytes()
    if sha256(data).hexdigest() != digest:
        raise ValueError(f"unexpected CPython file: {path}")
    return data.decode()


# The style numbers match reference.css. Coalesce neighboring runs and
# preserve all whitespace, so joining the rows reconstructs the original.
styles = [
    (Comment,), (Keyword,), (Literal.String,), (Literal.Number,),
    (Name.Function, Name.Builtin), (Name.Class, Name.Namespace), (Operator,),
]


def render(path, digest, lexer):
    source = read(path, digest)
    rows = [[]]
    for kind, text in lex(source, lexer(stripnl=False, ensurenl=False)):
        style = next((i for i, group in enumerate(styles, 1)
                      if any(kind in category for category in group)), 0)
        for index, part in enumerate(text.split("\n")):
            if index:
                rows.append([])
            if not part:
                continue
            row = rows[-1]
            if row and row[-1][1] == style:
                row[-1][0] += part
            else:
                row.append([part, style])
    if "\n".join("".join(x[0] for x in row) for row in rows) != source:
        raise ValueError(f"tokenization changed {path}")
    lines = [json.dumps(row, ensure_ascii=False, separators=(",", ":")) for row in rows]
    (output / (Path(path).name + ".txt")).write_text("[\n" + ",\n".join(lines) + "\n]\n")


render("Lib/statistics.py", "b7558385a2005432c0ae74a222866316bf4f9c3ed448555659e7014b1077173a", PythonLexer)
render("Python/bltinmodule.c", "25234c39aafcd1da77b9cf94938d9e72ffcbee9e76aed34fa6b235cc8ffe970a", CLexer)
license_text = read("LICENSE", "b0e25a78cffb43f4d92de8b61ccfa1f1f98ecbc22330b54b5251e7b6ba010231")
Path("scripts/licenses/cpython").write_text(license_text)
