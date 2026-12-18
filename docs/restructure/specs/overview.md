# Spec: docs/overview.md

**Purpose.** What Review Master is, the order of its priorities, what is in and out of scope, and
the few ideas a change must not undo. Every other page links here first.
**Projected lines:** about 60 (22 items, one or two lines each, five headings, link line).

Sources are at b7d8fa01. Write present tense only for what is built. Link, do not restate, where
`AGENTS.md` "The design" or a decision already states the rule.

## 1. Opening (no heading)

- What it is: one local application to review a change an agent submits and to explore a code
  base; both use the same viewer. Two bullets: reviewing (agent submits a snapshot, an optional
  comparison and a reading list; you read, comment, choose from the submitted answers) and
  exploring (open a repository or directory, search, follow names; an agent can point out code
  and leave notes in your window). — product — `overview.md:3-8`, `overview.md:16-18`
- Pointers, one line: README for installing, `using.md` for what a person can do, `roadmap.md`
  for what works today, `planned.md` for decided future work, `requirements.md`, `budgets.md`.
  Drop the old pointer to "design documents describe ideas for later releases". — product —
  `overview.md:10-12`

## 2. Priorities

- Five priorities decide trade-offs; the first four are in this order after correctness, the fifth
  applies to everything agents read. This order is stated nowhere else: keep it. — requirement —
  `overview.md:30-34`
- 1 Fast: every interaction has a budget; link `budgets.md`. — requirement — `overview.md:35`
- 2 Out of the box: nothing to configure before first use; link `AGENTS.md` (zero setup) and
  `requirements.md`. One line. — requirement — `overview.md:36-37`
- 3 Minimal: for viewing and exploring code, not editing it; the UI shows what a review needs and
  little else. — requirement — `overview.md:38-39`
- 4 Good defaults, then full configurability: no option is required; every setting can be changed
  by asking an agent (CLI or MCP); the answers a review offers and the guidance agents get are
  configuration too. One line plus link to D19. — requirement — `overview.md:40-44`
- 5 Written for capable agents: link D17 and `AGENTS.md`; do not restate the rule. — requirement —
  `overview.md:45-49`

## 3. Scope

- In scope, as one short list: exploring any repository at any commit or on disk, alone or compared
  with another commit, with no agent or review; code reviews between two snapshots over MCP or the
  CLI, including merged work and uncommitted work; a curated reading list with free-form sections
  and notes; whole-file diff with split as a toggle; explorer that reveals the open file;
  highlighting and go-to-definition with no checkout and no build; blocking and non-blocking
  reviews, private check-offs, comments delivered live to agents; location lists, tours and
  annotations from connected agents. — product — `overview.md:285-297`
- Deliberately left out: standalone questions, decisions, plans and other review types (link D34);
  typing code (the viewer is read-only, agents make changes); terminals, debuggers, extensions,
  source control operations; hosting (a local tool; the browser and the window run on the
  daemon's machine; it does not replace a pull request on a hosting service). — requirement —
  `overview.md:299-305`, `overview.md:215`
- Designed for, built later: one line linking `planned.md` (built-in assistant, dictation,
  reviewing a pull request with its description as the summary, D31) and naming "asking an agent
  for a change" as under consideration. Do not describe them here. — unbuilt — `overview.md:307-316`

## 4. The ideas it rests on

One line each, each with its decision link. These are the reasons someone would otherwise undo.

- A snapshot is the unit; a comparison is an optional layer on it. Link D13 and `AGENTS.md`; do
  not restate. — decision — `overview.md:102-107`
- People and agents choose the reading list: named sections (D32), an optional note per item, it
  can be empty, you or any agent can add to it; the explorer marks every change, listed or not.
  — product — `overview.md:109-113`
- Feedback is an append-only, numbered event log with a cursor; the stored state is the source of
  truth and events are only notifications, so an agent that missed events can read the current
  state. Link D6. — decision — `overview.md:115-119`
- Navigation comes in tiers: a parser tier that needs no setup and shows a ranked list when a name
  is ambiguous instead of guessing; precise indexes and a live language server are future tiers
  (link `planned.md`). Link D3. — decision — `overview.md:121-124`
- The client is thin and read-only: no editing, so no parsing, diffing or typing in the client; it
  draws rows the daemon computed and speaks a documented protocol, so it can be replaced without
  touching the daemon. Link D2. — reason — `overview.md:126-128`
- A location (a file and line range at a snapshot) is the shared unit: reading-list items, comment
  anchors, definitions, search hits and everything an agent shows are locations in the same
  clickable lists; any agent can reach the viewer through a few tools. Link D20. — decision —
  `overview.md:130-135`
- One daemon owns all data and heavy work; agents reach it over MCP or `rvw`, which are equal
  ways in. One sentence, link D5; no diagram (the crate layout is in `AGENTS.md`). — decision —
  `overview.md:53-54`
- Exploring and reviewing are one system (D22): one viewer with no modes; highlighting,
  navigation, search, location lists and annotations work the same with or without a review.
  — decision — `overview.md:143-145`, `overview.md:161-165`
- One lifecycle, belonging to what is asked: status, queue and history describe a request and your
  answer; exploring asks nothing, so it has no status and is never in the queue. Keep the reason:
  a status of its own would add states that mean nothing. — reason — `overview.md:167-171`
- What a review adds to the viewer: the submitted comparison, a reading list per revision and the
  answers to choose from; a repository can have its own reading list while exploring; comments
  made outside a review belong to the repository and any agent working there can pick them up.
  — product — `overview.md:173-178`
- The review store and the Git snapshot layer are kept apart where that helps code review; link
  D34 and `AGENTS.md`, no restatement. — decision — `overview.md:137-139`

## Considered and left out

- `overview.md:51-99` architecture text and component diagram — code states it (`AGENTS.md`
  crate list; `crates/*`); only the one-daemon sentence is carried (item in section 4).
- `overview.md:141-160` flow diagram and activity table — duplicate of the items in section 4.
- `overview.md:181-205` submit sequence diagram — code states it (`crates/server/src/operations.rs`,
  `crates/core`); design page dropped.
- `overview.md:207-216` "Is Electron the right shell?" — decision D1 holds it; the one scope fact
  (same machine) is carried in section 3.
- `overview.md:217-231` decision row "Decisions that need the owner" — history and stale (D1, D2
  decided; D4, D6, D9 now accepted); `decisions/README.md` index carries status.
- `overview.md:232-249` proposed stack — code states it (`Cargo.toml` files, `client/package.json`,
  `AGENTS.md` Development), and the heading is stale (built).
- `overview.md:250-282` requirement rows, budgets and what the client and idle-memory budgets
  count — owned by `budgets.md` and already in the `requirements.md` and `budgets.md` specs.
- `overview.md:318-382` security rows (324-329, 330-338 incl. port squatting, 339-345, 349-351,
  352-355, 372-374, 375-382) — owned by `security.md`; that spec already cites each range.
- `overview.md:383-431` requirement-to-page index — cut by the brief (history of the original asks).
- `overview.md:19-20`, `overview.md:25-26` in-brief bullets on the daemon and settings notices —
  duplicate of section 4 and of `using.md` settings items.

## Handoffs

- To `requirements.md`: it currently also carries `overview.md:299-306` (out of scope). The layout
  puts scope on `overview.md`; keep it in one place (here) and link from `requirements.md`. —
  requirement — `overview.md:299-306`
- To `planned.md`: the "Designed for, built later" list including "asking an agent to change code"
  as under consideration, not a requirement. — unbuilt — `overview.md:307-316`
