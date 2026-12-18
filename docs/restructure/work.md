# Work groups

Each group is one agent and one pull request. A group writes only:

- its own new pages;
- the old documents it owns, which it turns into stubs (see "How links survive the moves" in
  [README.md](README.md)).

Within a group, the agent follows its map rows and makes no structural choices. Where a row
says `terse`, the agent writes a sentence or a table row. Where it says `question`, the passage
moves unchanged.

## Every group

1. **Start from `main`.** Read `AGENTS.md` "Writing the documents", this folder and the map
   files for the group's documents.
2. **Rows to act on.** Do every row whose `mover` is the group. Leave rows with another mover
   in the stub, word for word. The group that owns an old document removes its `cut-…` rows and
   gives the reasons in the pull request, from each row's `evidence` and `note`. A cut row's
   `destination` says where the surviving statement lives (see [README.md](README.md)). Text added
   to an old document after `b7d8fa01` follows the section it sits in and gets a new map row.
3. **Fixing as you move.** Where a row's note says the text contradicts the code, write what
   the code does, citing the evidence the row names, and list the change in the pull request.
   Correct a status label only where a test or the code shows the behaviour. Leave decision
   statuses alone.
4. **Links.** A new page links to pages of its own group directly, and to anything else
   through the old path. New pages one directory down use `../` for links outside it.
5. **Checks.** Run `scripts/check-diagrams` and `scripts/docs-facts` (G0). Put the list of
   missing facts in the pull request, each with its row and reason.
6. **Review.** A fresh agent reviews the pull request, given this folder and the pull request.
   A lost requirement, a changed meaning or a broken link is a blocker. A merge needs only
   that, unless the group changes code (G0 and G8), when the usual rules in `AGENTS.md`
   apply.

## The groups

| Group | Old documents it owns | New pages it writes | Rows | Waits for |
| --- | --- | --- | ---: | --- |
| G0 Tooling | — | `scripts/check-diagrams` (subdirectories, as in #275), `scripts/docs-facts`, `scripts/check-docs` (sizes, links, run by `make lint`, with the old documents exempt until G12) | — | Nothing |
| G1 Reviews | `review-model.md`, `extensibility.md` | `reviews/*` | 795 | G0 |
| G2 Assistant | `assistant.md`, `voice.md` | `assistant/*` | 600 | G0 |
| G3 Settings | `configuration.md` | `settings/*` | 331 | G0 |
| G4 Decisions | `decisions.md` | `decisions/README.md`, `decisions/dNN-*.md` | 1,221 | G0 |
| G5 Setup | `zero-setup.md` | `setup/*` | 263 | G0 |
| G6 Agents | `mcp-api.md`, `viewer-api.md` | `agents/*` | 1,488 | #263, #262, #219 |
| G7 Top level | `overview.md`, `roadmap.md` | `overview.md`, `architecture.md`, `security.md`, `performance-budgets.md`, `roadmap.md`, `history/*` | 520 | #263, #262 |
| G8 Measurements | `measurements.md` | `measurements/*`; `desktop/acceptance.mjs` reads `measurements/README.md` | 936 | #219 |
| G9 Reading | `ui.md` | `reading/*` | 729 | #263, #262, #261, #219, #208 |
| G10 Code | `code-intelligence.md`, sections other than navigation | `code/*` | 251 | #262, #229 |
| G11 Navigation | `code-intelligence.md`, navigation sections; `offline-reference.md` | `navigation/*`, rows in `parser-support/` | 1,105 | #275, #263, G10 |
| G12 Links | every stub | the waiting rows (mover `G12`); all links rewritten; `AGENTS.md` and `README.md` updated; stubs and this folder deleted | 967 | all of the above |

"Rows" counts the old lines each group moves into its pages. Rows marked `cut-…` are removed
by the group that owns the old document.

## Order

```mermaid
flowchart LR
    G0["G0 tooling"] --> W1["G1 reviews<br/>G2 assistant<br/>G3 settings<br/>G4 decisions<br/>G5 setup"]
    P263["PR 263, 262, 219"] --> G6["G6 agents"]
    P263b["PR 263, 262"] --> G7["G7 top level"]
    P219["PR 219"] --> G8["G8 measurements"]
    P5["PR 263, 262, 261, 219, 208"] --> G9["G9 reading"]
    P229["PR 262, 229"] --> G10["G10 code"]
    G10 --> G11["G11 navigation"]
    P275["PR 275, 263"] --> G11
    W1 --> G12["G12 links and stubs"]
    G6 --> G12
    G7 --> G12
    G8 --> G12
    G9 --> G12
    G11 --> G12
```

- **Now, in parallel after G0:** G1 to G5. No open pull request touches `review-model.md`,
  `extensibility.md`, `assistant.md`, `voice.md` or `configuration.md`.
  - #263 changes one line of `zero-setup.md`, the D3 paragraph of `decisions.md`, and the
    D24 paragraph through #219 and #208. Those pull requests re-apply their lines to
    `setup/…`, `decisions/d03-…` and `decisions/d24-…` when they rebase. The map row shows
    where each line went, so this is mechanical.
- **After #263, #262 and #219 merge:** G6, G7 and G8.
- **After #261 and #208 also merge:** G9.
- **After #229 also merges:** G10.
- **After G10 and #275 merge:** G11. If #275 has not merged, G11 waits; it does not
  duplicate #275's pages.
- **Last:** G12.

G10 and G11 both own part of `code-intelligence.md`, so they run one after the other.

G11 is the part the owner asked for first, and it waits on #275, which only the owner merges.
Merging #275 is the step that unblocks it. If #263 is still open once G1 to G5 have merged,
G6, G7, G9 and G10 go ahead without it. #263 then moves its changed lines to the new pages when it
rebases, using the map to find each section's new page.

## Open pull requests that edit documents

| Pull request | Documents and sections | What the plan does |
| --- | --- | --- |
| #263 SCIP indexes, hover pins | `code-intelligence.md` (tiers, Tier 0, Tier 1), `decisions.md` (D3), `mcp-api.md` (feedback, commands), `overview.md` (owner decisions, seven ideas), `roadmap.md` (M2, M6), `ui.md` (pointing, navigation, location list), `viewer-api.md` (navigation, markdown), `zero-setup.md`, `README.md` | G6, G7, G9, G10 and G11 wait for it |
| #262 Markdown links | `code-intelligence.md` (Markdown), `overview.md` (security), `ui.md` (layout, Markdown, commenting), `viewer-api.md` (markdown) | G6, G7, G9 and G10 wait |
| #261 Inter font | `ui.md` (layout, appearance) | G9 waits |
| #229 Mermaid render time | `code-intelligence.md` (Markdown) | G10 waits |
| #219 Peek | `decisions.md` (D24, one line), `measurements.md` (navigation accuracy), `ui.md`, `viewer-api.md` | G6, G8 and G9 wait. Its D24 line is re-applied after G4 |
| #208 Find | `decisions.md` (D24, one line), `ui.md` (finding things) | G9 waits. Its D24 line is re-applied after G4 |
| #148, #145, #142 Rust, JS/TS and Java receivers | `code-intelligence.md` Tier 0 (+159, +205, +258), `measurements.md`, `ui.md`, `viewer-api.md` | No group waits. Untouched since 2026-12-15, and #275 lists their 37 entries. When revived, each re-targets its documentation to rows on #275's pages and `measurements/navigation.md`, not prose in Tier 0 |
| #275 parser support | `AGENTS.md`, `code-intelligence.md`, `scripts/check-diagrams`, new `parser-support*` | G11 waits. G0 makes the same `check-diagrams` change, so whichever merges second rebases trivially |
| #278 fixtures | `crates/server/tests/navigation/README.md` only | No conflict |
| #273 CI | `AGENTS.md` (development, merging) | No conflict with the new "Writing the documents" section |

## Group notes

- **G0:**
  - `scripts/check-docs` checks page and paragraph length and links, without Mermaid, so
    that it runs in `make lint`.
  - Until G12, files listed in `docs/restructure/legacy.txt` are exempt from the size check.
    The old documents and #275's notes pages are on that list until the owner decides how
    notes are split.
  - `scripts/docs-facts --map docs/restructure/map` checks each missing fact against its row.
- **G4:** one page per decision, named as in the map. `decisions/README.md` keeps the status
  table, grouped into principles and scope, platform, reviews, reading and the viewer, and the
  assistant. Cross-links between decisions become links between files. D23 keeps its page but
  is marked as the record of an outside review.
- **G6:** add a "Locations, lines and columns" section to `agents/README.md`. Its rules are
  now stated three times in `mcp-api.md`. Correct the receipt and wait-result examples, which
  lack `carried` and `removed`, and the list of idempotent tools, which lacks
  `withdraw_review`.
- **G8:**
  - `measurements/README.md` keeps every table row and phrase that `desktop/acceptance.mjs`
    asserts, with the same wording; the rows are listed in `map/measurements.tsv`.
  - The test's path changes to `docs/measurements/README.md` in the same pull request, which
    therefore needs CI.
  - A measurement keeps its date and commit where the text records them. Where it does not,
    the page says so instead of guessing.
- **G11:**
  - For each `move-language` row, compare the paragraph with the entries in its `evidence`.
    Facts the entries already state are cut. A reader-visible fact that is missing becomes a
    row on the language page. An implementation fact that is missing goes into the entry's
    notes.
  - A contradiction goes on #275's disagreements page.
  - The Rust card material from `offline-reference.md` goes to `parser-support/notes/rust.md`
    in the same way.
- **G12:**
  - Do the waiting rows by destination page.
  - Rewrite every link to its final target, and check that no link still points at a stub.
  - Update `AGENTS.md` where it names old files: "a change to the review model usually touches
    `docs/review-model.md`, `docs/mcp-api.md` and `docs/ui.md`" becomes `reviews/`, `agents/`
    and `reading/`.
  - Update the documents table in `README.md`.
  - Delete the stubs, `legacy.txt` and this folder.
