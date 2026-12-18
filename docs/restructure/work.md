# Work groups

Each group is one agent and one pull request. Groups W1–W5 only add new files, and the old
documents stay in place, so W1–W5 can run in parallel and conflict with no open pull request.
W6 follows #275. W7 runs last.

The agent for a group writes from its spec in [specs/](specs/) and the source lines at
`b7d8fa01`. Where a spec item and the code disagree, the code wins and the item is dropped or
corrected. Projected sizes, counted as `wc -l` counts them, are in [README.md](README.md). A page
over its projection by more than a quarter is cut again before review.

| Group | Pages | Specs | Kind of change |
| --- | --- | --- | --- |
| W1 | `using.md`, `requirements.md`, `security.md` | using, requirements, security | documents |
| W2 | `agents.md` | agents | documents |
| W3 | `decisions/` (index and five topic pages) | decisions-* | documents |
| W4 | `planned.md` | planned | documents |
| W5 | `budgets.md`, `desktop/acceptance.mjs` | budgets | code: full CI, normal review and merge |
| W6 | language rows on the #275 pages; delete `notes/` and working pages | parser-support-rows | documents, after #275 |
| W7 | rewrite `overview.md` and `roadmap.md`; delete the old documents; fix links | overview, roadmap | documents, last |

## Notes per group

- **W1.** `using.md` is [example-using.md](example-using.md), checked against the code once more;
  its spec lists the example's bullets with their sources.
- **W3.** D4, D5, D6, D7, D9, D21, D22 and D33 are marked accepted as built. Every D-number stays
  in the index.
- **W4.** Where an open issue states a plan (#20, #55, #260), `planned.md` links the issue.
- **W5.**
  - `acceptance.mjs` reads `docs/budgets.md` with the new row names in the spec. It checks idle
    memory and client JavaScript as table rows.
  - Each checked row carries a date and a commit.
  - The old `measurements.md` stays until W7, so nothing breaks in between.
- **W6.**
  - The C++ out-of-line lookup failure was read from the code, not run. W6 writes the fixture
    `cpp/out-of-line-body-lookup.cpp` and adds the row with the status the fixture shows.
  - Before `wrong-answers.md` and `disagreements.md` are deleted, their entries become row statuses.
  - Fixture ids stay on the rows.
- **W7.**
  - Rewrite `overview.md` and `roadmap.md` in place from their specs. The budget table leaves
    `overview.md` for `budgets.md`.
  - Delete the 13 other old documents and this folder.
  - `scripts/check-diagrams` does not scan `AGENTS.md`. Grep `AGENTS.md` and `README.md` for
    every deleted name and repoint each mention:
    - `decisions.md` → `decisions/README.md`;
    - `mcp-api.md` → `agents.md`;
    - `measurements.md` and the budgets in `overview.md` → `budgets.md`;
    - `zero-setup.md` → `requirements.md#out-of-the-box`;
    - `extensibility.md` → D34;
    - `configuration.md` → D12.
  - Update `README.md`'s document table and `docs/README.md`.
  - `scripts/check-diagrams` must pass.

## Open pull requests

New pages conflict with nothing. Every conflict comes with W7, as a modify/delete or as a
rewrite of `overview.md` or `roadmap.md`. On a rebase after W7, an open pull request
drops its edit to an old document. It carries the edit to a new page only if the edit changes:

- what a person can do;
- a requirement;
- a decision;
- a budget's latest number.

Text an open pull request adds follows the same rule as the new pages.

| PR | Edits | What survives on the new pages |
| --- | --- | --- |
| #275 | parser-support pages, `code-intelligence.md`, `AGENTS.md` | language pages stay; its `code-intelligence.md` and `AGENTS.md` edits drop; W6 follows it |
| #263 | SCIP attach: many documents, README | `using.md` line, `agents.md` table rows, D3 status, `planned.md` item removed once built |
| #262 | external Markdown links | one `using.md` line |
| #219 | Peek scrolling | `using.md` line if it changes what a person can do; a budget number if one changed |
| #208 | Find placement | `using.md` line; D-entry only if a decision changed |
| #148, #145, #142 | method preloading | budget's latest number only; the history rows drop |
| #261, #229 | font, Mermaid timing | nothing unless a budget number changed |

A pull request that merges before W7 lands its change in the old text. W7 reads
`git diff b7d8fa01 -- docs/` and carries each surviving part to the new pages. A pull request that merges after W7 re-applies only its surviving change.
