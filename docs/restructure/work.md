# Work groups

Each group is one agent and one pull request. Groups W1–W5 only add or rewrite their own pages,
and the old documents stay in place, so W1–W5 can run in parallel. W6 and W7 run last.

The agent for a group writes from its spec in [specs/](specs/) and the source lines at
`b7d8fa01`. Where a spec item and the code disagree, the code wins and the item is dropped or
corrected. Projected sizes are in [README.md](README.md). A page over its projection by more than
a quarter is cut again before review.

| Group | Pages | Specs | Kind of change |
| --- | --- | --- | --- |
| W1 | `overview.md` (rewrite), `using.md`, `requirements.md`, `security.md` | overview, using, requirements, security | documents |
| W2 | `agents.md` | agents | documents |
| W3 | `decisions/` (index and five topic pages) | decisions-* | documents |
| W4 | `roadmap.md` (rewrite), `planned.md` | roadmap, planned | documents |
| W5 | `budgets.md`, `desktop/acceptance.mjs` | budgets | code: full CI, normal review and merge |
| W6 | language rows on the #275 pages; delete `notes/` and working pages | parser-support-rows | documents, after #275 |
| W7 | delete the old documents; fix links | — | documents, last |

## Notes per group

- **W1.** `overview.md` is rewritten in place. Its budget table moves to W5. `using.md` starts from
  [example-using.md](example-using.md).
- **W3.** D4, D5, D6, D7, D9, D21, D22 and D33 are marked accepted as built. Every D-number stays
  in the index.
- **W4.** `roadmap.md` is rewritten in place. Where an open issue states a plan (#20, #55, #260),
  `planned.md` links the issue.
- **W5.**
  - `acceptance.mjs` reads `docs/budgets.md` with the new row names in the spec. It checks idle
    memory and client JavaScript as table rows.
  - Each checked row carries a date and a commit.
  - The old `measurements.md` stays until W7, so nothing breaks in between.
- **W6.** The C++ out-of-line lookup row needs the fixture `cpp/out-of-line-body-lookup.cpp`
  marked `known failure`. Fixture ids stay on the rows.
- **W7.**
  - Delete the 13 old documents and this folder.
  - Point `AGENTS.md` at `agents.md` (was `mcp-api.md`), `budgets.md` (was `measurements.md`) and
    `requirements.md#out-of-the-box` (was `zero-setup.md`).
  - Fix `README.md` links and inbound anchors, and update `docs/README.md`.
  - `scripts/check-diagrams` must pass.

## Open pull requests

New pages conflict with nothing, and W1 and W4 rewrite only `overview.md` and `roadmap.md`. The
rest of the conflicts come with W7, as modify/delete. On a rebase after W7, an open pull request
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

W1 and W4 conflict with #263 and #262 on `overview.md` and `roadmap.md`. Whichever merges second
takes the new text and re-applies only a surviving change.
