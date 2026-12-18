# Documentation restructure: the plan

At `b7d8fa01`, the 15 documents in `docs/` held 9,744 lines. Under the owner's rule they become
15 pages of about 1,340 lines, against a cap of 3,150. The #275 language pages are counted
separately. The rule is in `AGENTS.md`:

- For what is built, the code and its tests are the source of truth.
- A page keeps only what the code cannot say.
- When unsure, the sentence goes.

This folder is the working plan. The last group deletes it.

## Layout and projected size

```text
docs/
├── README.md                  ~20   map of pages
├── overview.md                ~50   what it is, priority order, scope, links to the key decisions
├── using.md                  ~155   what a person can do today, area by area
├── requirements.md            ~66   requirements a change must keep, with reasons
├── security.md                ~75   trust boundaries, each requirement with its enforcing code
├── agents.md                 ~113   MCP/CLI operation table, rules across tools, limits agents hit
├── budgets.md                 ~68   each budget, latest number, date, commit; unmeasured budgets
├── roadmap.md                 ~89   today, next, open questions
├── planned.md                ~135   decided commitments for unbuilt work
├── decisions/
│   ├── README.md              ~50   index of D1–D35 with status
│   ├── principles.md          ~79   D12 D13 D17 D19 D34
│   ├── platform.md            ~94   D1 D2 D5 D6 D7 D9
│   ├── reviews.md            ~124   D4 D18 D21 D22 D25 D31 D32 D33
│   ├── reading.md            ~109   D3 D15 D24 D26 D29 D30 D35
│   └── assistant.md          ~109   D10 D11 D14 D16 D20 D27 D28
└── parser-support.md, parser-support/<lang>.md   (#275, not counted; each row gains a status)
                             ~1,340 in all, blank lines included
```

**How the projections were made.** They count blank lines, as `wc -l` does. `using.md` is
[example-using.md](example-using.md), written in full: 155 lines for 56 bullets, about two lines
a bullet. A decision in the five-field form is about 15 lines (D9 in [example.md](example.md)).

**D8 and D23.** They keep index rows only. D8 is superseded by D34. D23's reasons move into D4
and `security.md`.

**The old pages go.** What survives from them is on the pages above. That covers:

- the design pages;
- the field references in `mcp-api.md` and `viewer-api.md`;
- the history in `measurements.md`;
- `offline-reference.md`, `voice.md`, `extensibility.md`, `zero-setup.md` and `configuration.md`.

## The instrument

[specs/](specs/) holds one spec per new page. A spec has two parts:

1. The items the page states. Each item gives what to state, its type, and its source as
   `doc.md:start-end` at `b7d8fa01`.
2. "Considered and left out": every requirement, decision or limit the page does not carry, each
   with its reason.

Items found while writing one spec but belonging to another page were moved into that page's
spec, so a group reads only its own.

A page is written from its spec and the source lines. **Everything not in a spec goes.**

The old section maps are dropped. Their actions pointed at notes pages and design pages, and
neither will exist.

**Coverage check.** After the moves, a script checked every passage of kind requirement or
decision in the old maps, 138 in all. Each is cited by a spec item or a left-out line, except
D29's rejected merged control, which its decision carries as an alternative.

## Where specs overlap, one page holds the fact

| Fact | Holder | Others link |
| --- | --- | --- |
| A renamed setting keeps working as an alias (not built) | `requirements.md` | `agents.md` |
| The navigation accuracy bar (proposed) | `budgets.md` | `requirements.md`, `planned.md` |
| Security rules for the unbuilt assistant and voice | `planned.md` | `security.md` |
| Security rules for the precise index tier | `security.md` | `planned.md` |
| The assistant is off until a connection is set up | D12 | `planned.md`, `using.md` |
| What is deliberately out of scope | `overview.md` | `requirements.md` |
| What the code renderer must do (roadmap 98–116) | `requirements.md` | D2 |
| Zero setup | `requirements.md#out-of-the-box` | `AGENTS.md` |
| Kotlin, Swift, Ruby, Zig, Lua as navigation goals | `planned.md` | |
| A question box only asks the assistant | D27 | the roadmap drops its open row |

## Drift the specs found

Where the old text and the code disagree, the specs mark it, and the pages follow the code.

- **Built, but the old text calls it proposed:**
  - comparing with an earlier revision;
  - explorer filters;
  - `rvw uninstall` and `rvw sessions`;
  - desktop notifications;
  - comments with no review.
- **Called current, but not built:**
  - the symbols list;
  - folding;
  - the whitespace toggle;
  - go to implementation;
  - the `q`, `a`, `o` and `f` keys;
  - the built-in assistant (only its settings exist).
- **Settings tools.** The old operation table lists get, list and unset settings as MCP tools.
  MCP offers only `find_settings` and `change_settings`.
- **D9.** Git does revisions, merge bases, objects, the index, attributes, ignore rules and the
  pin refs. The daemon reads working-tree files itself. The gitoxide crates decode, hash and
  diff.
- **C++ lookup.** Reading the code shows that `helper()` inside `int detail::Reader::run()`
  jumps to the global `helper`. This has not been run yet. The old scope rules describe only the
  condition check. W6 adds the fixture and, if it confirms the failure, a known-failure row.
- **Unread settings.** `viewer.fold_unchanged` and `viewer.split.sync_scroll` are declared, but
  nothing reads them.

## Order of work

See [work.md](work.md). The new pages are new files, so they conflict with nothing. One final
pull request rewrites `overview.md` and `roadmap.md` in place and deletes the old documents.
