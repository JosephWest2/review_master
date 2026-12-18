# The documents

For what is built, the code and its tests are the source of truth. These pages hold what the code
cannot say. The writing rules are in `AGENTS.md` under "Writing the documents".

The pages are being cut to the layout below; the plan is in
[restructure/README.md](restructure/README.md). Until a page lands, its material is still in the
old documents, and paths shown in code format do not exist yet.

| Page | What it holds |
| --- | --- |
| [overview.md](overview.md) | What Review Master is, the order of its priorities, scope, the ideas a change must not undo |
| `using.md` | What a person can do today, area by area |
| `requirements.md` | Requirements a change must keep, with the reason, where the code does not state them |
| `security.md` | Trust boundaries and the security requirements, each with the code that enforces it |
| `agents.md` | Which operations MCP and `rvw` offer, rules across tools, limits an agent can hit |
| `budgets.md` | Every performance budget with its latest number, date and commit (read by `desktop/acceptance.mjs`) |
| [roadmap.md](roadmap.md) | What works today, what is next, open questions |
| `planned.md` | What is decided about work not yet built, and what it must satisfy |
| `decisions/README.md` | Index of D1–D35 with status; the records are on `principles.md`, `platform.md`, `reviews.md`, `reading.md` and `assistant.md` |
| `parser-support.md` | What navigation gives in each language, one row per case with a status (PR #275) |
