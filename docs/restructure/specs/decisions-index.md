# Spec: docs/decisions/README.md

Purpose: index of D1–D35 with status and topic page, plus the form and status vocabulary. Projected lines: ~50 (intro 4, table 37, headings and blanks).

## Sections

### Intro (3–4 lines)
- Each entry states only five fields: the decision, its status, the reason, what would change it, and the alternatives with a brief reason each. A requirement belongs on requirements.md, not in a decision. Type: decision. Source: decisions.md:1-8 (form only; drop spike/MVP history).
- Status vocabulary, one line each: **Accepted** (owner agreed, date); **Accepted as built** (built this way, recorded as the working choice); **From the owner** (working design given by the owner, parts may be unbuilt); **Proposed**; **Under consideration**; **Superseded by Dn**; **History** (no decision; Git keeps the text). Type: decision. Source: decisions.md:3-5.
- Only the owner moves a decision from From the owner / Proposed to Accepted. Type: requirement. Source: decisions.md:3-5.

### Index table (# | Decision | Status | Page), 35 rows. Source: decisions.md:9-46, statuses refreshed as below.
| # | Title | Status to write | Page |
|---|---|---|---|
| D1 | Application shell | Accepted 2026-12-12 | platform |
| D2 | Code viewer | Accepted 2026-12-12 | platform |
| D3 | Navigation without a language server | Proposed; parser tier built, index and language-server tiers not built | reading |
| D4 | Enforcing a blocking review | Accepted as built (`rvw gate`) | reviews |
| D5 | One Rust daemon | Accepted as built | platform |
| D6 | Feedback delivery | Accepted as built (long-poll wait); callback URL not built | platform |
| D7 | Where highlighting happens | Accepted as built | platform |
| D8 | Plugin mechanism | Superseded by D34: no review types beyond code (one line, no body) | — |
| D9 | Reading repositories | Accepted as built, 2026-12-17 | platform |
| D10 | Assistant runtime | From the owner 2026-12-11 (both ways to connect); not built; per-client checks open | assistant |
| D11 | Voice providers | Proposed; not built | assistant |
| D12 | Settings | Accepted 2026-12-11; one point open | principles |
| D13 | A diff is a layer | Accepted 2026-12-11; control form superseded by D29 | principles |
| D14 | Changing code from inside Review Master | Under consideration | assistant |
| D15 | Pointing, not a cursor | From the owner 2026-12-11; built except the symbols list | reading |
| D16 | Who answers a question | From the owner 2026-12-11; routing of `q` superseded by D27 and D25 | assistant |
| D17 | Agent-facing guidance assumes capable agents | Accepted 2026-12-11 | principles |
| D18 | The submission sets the response options | From the owner 2026-12-11; built | reviews |
| D19 | Mechanism in the core, behaviour in configuration | From the owner 2026-12-11; selectors not built | principles |
| D20 | The viewer's tools are open to any agent | From the owner 2026-12-11; built except `draft_comment` | assistant |
| D21 | A queue and a history, and status that does not follow Git | Accepted as built | reviews |
| D22 | Exploring and reviewing are one system | Accepted as built | reviews |
| D23 | Changes from the outside review of 2026-12-11 | History: no decision; each change lives in the rule it produced (D4, security) (one line, no body) | — |
| D24 | Solid code, a plain header and a curated reading list | From the owner 2026-12-11; built | reading |
| D25 | One list of everything, and plain comment and question boxes | Plain comments accepted 2026-12-12; launcher built; question box awaits the assistant | reviews |
| D26 | A right panel that can be put away | From the owner 2026-12-11; note bar and summary built, assistant panel not | reading |
| D27 | Questions are answered where they are asked | From the owner 2026-12-11; not built | assistant |
| D28 | Model, effort and selectors are set in the assistant panel | From the owner 2026-12-11; settings declared, panel not built | assistant |
| D29 | A compact comparison control that agents can set | From the owner 2026-12-11; built | reading |
| D30 | File filters in the explorer | From the owner 2026-12-11; built (fix title: five filters, not "four") | reading |
| D31 | A pull request can be reviewed | From the owner 2026-12-11; not built | reviews |
| D32 | The sections of a reading list are free-form | Accepted 2026-12-12; built | reviews |
| D33 | An item the owner added is the owner's | Accepted as built | reviews |
| D34 | Project scope | Accepted 2026-12-12 | principles |
| D35 | Documentation beside the code | Accepted 2026-12-12; built | reading |

Notes for the writer:
- Anchors: each topic page uses `## Dn: Title` headings so `decisions/<page>.md#dn-...` links resolve; the index links each row to that anchor. D8 and D23 rows link nowhere (no body).
- Fix D35 heading to `D35: Documentation beside the code` (colon was missing, decisions.md:1399).
- D9 is titled "Reading repositories": the decision is which program reads what, not which library.

## Considered and left out
- decisions.md:5-7 spike references and pointer to the measurement report: history; budgets.md is linked from the pages that need it.
- overview.md:217-231 "Decisions that need the owner" table: duplicate of D1, D2, D3, D4, D6, D10 entries and of this index; the 45 s wait default is the `server.wait_ms` setting, named by agents.md item 34.
- docs/restructure plan of one page per decision (work.md:43, 120; questions.md layout question): replaced by five topic pages per the brief; 33 bodies at 10–15 lines fit five pages under 250 each.

Handoffs: merged into the target specs.
