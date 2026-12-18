# Spec: docs/decisions/reviews.md

Purpose: what a review is and how it is answered, listed, kept and enforced. Projected lines: ~120 (8 entries × ~14 + 4).

## D4: Enforcing a blocking review
- Decision: tool descriptions tell agents to wait; `rvw gate` in a local Git hook gives a repository that wants one a hard stop. The caller names the review, revision and expected option. Type: decision. Source: decisions.md:179-185.
- Status: Accepted as built (crates/core/src/reviews.rs `gate`; crates/core/tests/review.rs, crates/rvw/tests/lifecycle/review.rs).
- Why the caller names the option: each review defines its own options and even `ship` can mean different things on two reviews; the gate compares ids and never interprets labels. A pending blocking review of the same tree still stops it, so an old answer cannot pass while a new blocker waits. Type: reason. Source: decisions.md:200-204, 1025.
- What it protects against: slips by capable, cooperative agents (wrong commit merged, change after approval); not an agent set on cheating; optional, not a constraint on every agent (D17). Type: reason. Source: decisions.md:215-220.
- What would change it: a need for enforcement where merges happen; then an approval exported as a signed record CI can verify, with the hosting integration. Source: decisions.md:211-213.
- Alternatives: the agent waits only (depends on instructions; kept as the default); a status on the hosting service (ties a local tool to a service and credentials; left until needed). Source: decisions.md:173-177.

## D18: The submission sets the response options
- Decision: the submitting agent sets the options (id, label, optional description of what it will do); a response is one option plus a note; nothing is fixed as accept or reject; no verdict per item, check-offs are a reading aid. Type: decision. Source: decisions.md:775-785.
- Status: From the owner 2026-12-11; built (defaults in crates/git/src/code.rs `default_options`).
- Why: a fixed verdict backs the tool into a corner: one review needs only *Seen*, another three alternatives; people comment where they have something to say and answer the whole. In the core because viewer and agent need one record of the choice on the revision read. Type: reason. Source: decisions.md:768-773, 787-789.
- Reasons for the built additions, one line each: defaults (Approve/Request changes when blocking, Seen otherwise) so no field is required; equal emphasis so *Keep A* / *Keep B* need no extra verdict; one reading rule for all choices; check-offs do not wake the agent because it does not act on them. Type: reason. Source: decisions.md:796-799.
- What would change it: none stated; write "nothing foreseen".
- Alternative: approve/changes-requested declared by kind, with per-item marks gating approval; rejected above. Source: decisions.md:768-770.

## D21: A queue and a history, and status that does not follow Git
- Decision: two lists: the queue (waiting for you) and the history (dealt with, can be reopened); responding moves a review from one to the other; no status changes because of Git. Type: decision. Source: decisions.md:932-934, 948.
- Status: Accepted as built (no merge detection in crates/core).
- Why no Git-driven status: it worked for some reviews only: squash or rebase changes commit ids, a question has no commits, uncommitted work is on no branch; with a history it changed nothing visible. Type: reason. Source: decisions.md:948.
- Reasons, one line each: a revision brings a review back to the queue but a thread reply does not, because the queue is for what needs an answer; a history entry keeps its pinned commits because history must open the code. Type: reason. Source: decisions.md:950-951.
- Delegated answers: you can hand your answer to a coding agent, including the author; it records the option, closes, or both. Type: decision. Source: decisions.md:936-941.
- Costs: pinned commits of abandoned work stay until removed or aged out; a reply on an answered review is easier to miss. Source: decisions.md:955-957.
- What would change it: none stated; write "nothing foreseen".
- Alternatives: one inbox with Git-driven closing (above); archiving after a retention period (replaced by keeping pins). Source: decisions.md:927-930, 951.

## D22: Exploring and reviewing are one system
- Decision: both open a snapshot in the same viewer; a review adds a request to answer; exploring has no request and so no status: the same lifecycle with nothing in it, not a second one. Type: decision. Source: decisions.md:970-983.
- Status: Accepted as built (threads stored with no review, crates/core/src/schema.sql; waiting reviews shown on a repository, client/src/App.tsx).
- Reasons for the joins: a comment with no review belongs to the repository because notes made while reading are worth as much to the next agent; a repository shows reviews waiting on it because the queue was the only way in; opening a review stays in the same window because a review is the repository at a comparison with a list and a request added. Type: reason. Source: decisions.md:989-992.
- Costs: comments with no review have no agent waiting; the header must make clear whether a review is open. Source: decisions.md:999-1002.
- What would change it: none stated; write "nothing foreseen".
- Alternative: give an exploration a status, a placeholder option or a queue entry: looks joined, adds states that mean nothing. Source: decisions.md:980-982.

## D25: One list of everything, and plain comment and question boxes
- Decision: one list, newest first, filtered by repository and blocking, with dealt-with items *resolved* and folded; the launcher holds it; `c` opens a comment and `q` a question, and a box never changes kind. Comments carry no intent: people and agents write what they mean and the model interprets it; nothing asks either party to classify text. Type: decision. Source: decisions.md:1096-1103, 1110-1114, 1121-1124.
- Status: plain comments accepted 2026-12-12; launcher built; question box awaits the assistant.
- Why: menus and sections ("waiting on you", repositories, history) were heavier than a filter; the launcher has room for reviews beside repositories and keeps the review screen's width. Interpretation belongs to the model. Type: reason. Source: decisions.md:1099, 1110-1112, 1122-1124.
- Mapping: *resolved* is D21's history; resolving an item yourself is closing it; stored statuses do not change. Type: decision. Source: decisions.md:1105-1108.
- What would change it: none stated; write "nothing foreseen".
- Alternatives: sidebar tabs (tried in round 2, dropped); a rail at the far left (drawn in round 3, launcher chosen); an intent picker on comments (classification left to the model). Source: decisions.md:1103, 1121-1124, 1101.

## D31: A pull request can be reviewed
- Decision: Review Master should be usable to review a pull request; its description is the review's summary. Type: decision. Source: decisions.md:1295-1297.
- Status: From the owner 2026-12-11; not built; planned after the first usable version.
- Requirements the design must satisfy: read through the hosting service's own signed-in CLI (`gh` first), run as the owner would; the daemon does not look for or read tokens; nothing written back to the hosting service until decided. Type: requirement. Source: decisions.md:1312-1315, 1319-1321.
- What would change it: none stated.
- Writer note: the proposed form (`rvw pr`, revisions on new commits) goes to planned.md (handoff), not here.

## D32: The sections of a reading list are free-form
- Decision: the author names sections and sets the reading order; the program has no built-in section names; one level. Type: decision. Source: decisions.md:1327-1329, 1335.
- Status: Accepted 2026-12-12; built.
- Why: the author knows which order makes the code easiest to read (e.g. authentication then front end, or entry point to storage). Type: reason. Source: decisions.md:1331-1333.
- Applying it: a section name carries no rank, colour or policy; the rubric may advise but imposes no categories, quota or priority field. Type: requirement. Source: decisions.md:1344, 1346-1347.
- What would change it: none stated; write "nothing foreseen".
- Alternative: built-in priority categories (old priorities now read as section titles). Source: decisions.md:1346-1347.

## D33: An item the owner added is the owner's
- Decision: an item the owner added stays until the owner removes it; an agent's new list replaces agents' items and keeps the owner's with their check-offs; where both name the same place there is one entry, still the owner's. Type: decision. Source: decisions.md:1363-1367.
- Status: Accepted as built (crates/core/src/lists.rs `remove_own_item`, `added_by`).
- Why: amending or a new revision could silently drop an item the owner added. Type: reason. Source: decisions.md:1358-1361.
- What would change it: none stated.
- Alternative: an agent's list replaces the whole list (the bug this settled). Source: decisions.md:1358-1361.

## Considered and left out
- decisions.md:167-171 question text: folded into the decision line.
- decisions.md:183-199 gate exit conditions and edge cases: handed to agents.md (rules across tools), below.
- decisions.md:207-213 hook coverage: handed to agents.md; hosted-CI sentence kept as D4's "what would change it".
- decisions.md:800 `r` opens options: product, code (client); history clause dropped.
- decisions.md:947, 949 statuses as stored, withdrawn vs closed: code (crates/core/src/schema.sql `ended`, crates/core/src/reviews.rs).
- decisions.md:936-941 delegated-answer detail (records session, reading policy, drafts and undo window): code (crates/core/src/reviews.rs; `record_review_decision` in crates/server/src/operations.rs).
- decisions.md:989-990 thread storage detail (path, quoted text, content id): code (crates/core/src/schema.sql).
- decisions.md:994-995 reading lists in both uses: product, using.md.
- decisions.md:1011-1053 D23 whole entry: history; its reasons are carried in D4 (1025) and security handoff (1030); the found-index reason goes to reading spec D3.
- decisions.md:1105-1108 kept as mapping; 1116-1117 question for the submitting agent is a comment: carried in D27 (assistant spec).
- decisions.md:1125-1126 exploring as a resolvable item: open question already in roadmap.md (Exploring row).
- decisions.md:1299-1311 D31 proposed form: unbuilt mechanism, handed to planned.md.
- decisions.md:1322-1323 D31 open (existing comments, timing): roadmap.md:303-305 holds it.
- decisions.md:1335-1338, 1342-1343, 1345, 1348-1351 D32 shape and details: product/code (client reading list; review-model rules in code).
- decisions.md:1375-1377 D33 missing-file state and issue #22: code (crates/core/tests/review.rs); issue history.

## Handoffs
- agents.md (rules across tools): `rvw gate` exits 0 only if the named review is in this repository, the named revision is still latest, its head tree matches the commit, the delivered answer is the named option and the review is not withdrawn (closure keeps an answer), and no blocking review of that tree is pending; a response in its undo window counts as pending; tree comparison allows a rebase or squash that keeps the files. Type: limit. Source: decisions.md:183-198.
- agents.md: `pre-push` is the dependable hook; `pre-merge-commit` does not run for fast-forward merges or hand-resolved conflicts; the gate does not work in hosted CI. Type: limit. Source: decisions.md:207-212.
- security.md: an agent can record an approval, including on its own review; the gate assumes it records the reader's instruction accurately; independent enforcement needs a boundary outside the machine. Type: requirement. Source: decisions.md:217-220.
- roadmap.md (open questions): D18 not settled: may the reader add or change options; may an option ask for more than a note; may more than one be chosen. Source: decisions.md:802-808.
- roadmap.md: D21: should a reply that asks you something return a review to the queue (retention question already there). Source: decisions.md:960-961.
- roadmap.md: D22: whether an explored repository appears in history; whether you can start a review yourself. Source: decisions.md:1004-1009.
- roadmap.md: D33: may an agent rewrite the note on an owner's item (already roadmap row). Source: decisions.md:1371-1373.
- planned.md: D31 proposed form: `rvw pr <number or URL>` opens a pull request as a review with its title, description as summary, base and head; summary card links to it; no reading list until written; re-running adds a revision. Type: unbuilt. Source: decisions.md:1301-1309.
