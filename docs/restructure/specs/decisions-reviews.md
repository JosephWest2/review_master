# Spec: docs/decisions/reviews.md

Purpose: what a review is and how it is answered, listed, kept and enforced. Each entry has only the five fields: Decision / Status / Why / What would change it / Alternatives. Projected lines: ~124 (8 entries × ~15 with blanks + 4).

## D4: Enforcing a blocking review
- Decision: tool descriptions tell agents to wait; `rvw gate` in a local Git hook gives a repository that wants one a hard stop. The caller names the review, revision and expected option; a pending blocking review of the same tree still stops it. Type: decision. Source: decisions.md:179-185, 1025.
- Status: Accepted as built.
- Why: each review defines its own options and even `ship` can mean different things on two reviews, so the gate compares ids and never interprets labels. It guards against slips by capable, cooperative agents (wrong commit merged, change after approval), not an agent set on cheating, and is optional (D17). Type: reason. Source: decisions.md:200-204, 215-220.
- What would change it: a need for enforcement where merges happen; then an approval exported as a signed record CI can verify, with the hosting integration. Source: decisions.md:211-213.
- Alternatives: the agent waits only (depends on instructions; kept as the default); a status on the hosting service (ties a local tool to a service and credentials). Source: decisions.md:173-177.

## D18: The submission sets the response options
- Decision: the submitting agent sets the options (id, label, optional description of what it will do); a response is one option plus a note; nothing is fixed as accept or reject; no verdict per item, check-offs are a reading aid. Type: decision. Source: decisions.md:775-785.
- Status: From the owner 2026-12-11; built.
- Why: a fixed verdict backs the tool into a corner: one review needs only *Seen*, another three alternatives; people comment where they have something to say and answer the whole. In the core because viewer and agent need one record of the choice on the revision read. Type: reason. Source: decisions.md:768-773, 787-789.
- What would change it: nothing foreseen.
- Alternative: approve/changes-requested declared by kind, with per-item marks gating approval; rejected above. Source: decisions.md:768-770.

## D21: A queue and a history, and status that does not follow Git
- Decision: two lists: the queue (waiting for you) and the history (dealt with, can be reopened); responding moves a review from one to the other; no status changes because of Git. Type: decision. Source: decisions.md:932-934, 948.
- Status: Accepted as built.
- Why: Git-driven status worked for some reviews only: squash or rebase changes commit ids, a question has no commits, uncommitted work is on no branch; with a history it changed nothing visible. Type: reason. Source: decisions.md:948.
- What would change it: nothing foreseen.
- Alternatives: one inbox with Git-driven closing (above); archiving after a retention period (history must open the code, so pins are kept). Source: decisions.md:927-930, 951.

## D22: Exploring and reviewing are one system
- Decision: both open a snapshot in the same viewer; a review adds a request to answer; exploring has no request and so no status: the same lifecycle with nothing in it, not a second one. Type: decision. Source: decisions.md:970-983.
- Status: Accepted as built.
- Why: notes made while reading are worth as much to the next agent, so a comment with no review belongs to the repository; a review is the repository at a comparison with a list and a request added, so it opens in the same window. Type: reason. Source: decisions.md:989-992.
- What would change it: nothing foreseen.
- Alternative: give an exploration a status, a placeholder option or a queue entry: looks joined, adds states that mean nothing. Source: decisions.md:980-982.

## D25: One list of everything, and plain comment and question boxes
- Decision: one list, newest first, filtered by repository and blocking, with dealt-with items *resolved* and folded; the launcher holds it; `c` opens a comment and `q` a question, and a box never changes kind. Comments carry no intent: people and agents write what they mean and the model interprets it. Type: decision. Source: decisions.md:1096-1103, 1110-1114, 1121-1124.
- Status: Plain comments accepted 2026-12-12; launcher built; question box awaits the assistant.
- Why: menus and sections ("waiting on you", repositories, history) were heavier than a filter; the launcher has room for reviews beside repositories and keeps the review screen's width. Interpretation belongs to the model. Type: reason. Source: decisions.md:1099, 1110-1112, 1122-1124.
- What would change it: nothing foreseen.
- Alternatives: sidebar tabs (heavier than a filter); a rail at the far left (the launcher has more room); an intent picker on comments (classification is the model's). Source: decisions.md:1101, 1103, 1121-1124.

## D31: A pull request can be reviewed
- Decision: Review Master should be usable to review a pull request; its description is the review's summary; it is read through the hosting service's own signed-in CLI (`gh` first), and nothing is written back to the hosting service until decided. Type: decision. Source: decisions.md:1295-1297, 1312-1321.
- Status: From the owner 2026-12-11; not built; planned after the first usable version.
- Why: none stated; the writer omits the field or writes "none recorded".
- What would change it: none stated.
- Alternatives: none recorded.
- Writer note: the proposed form (`rvw pr`, revisions on new commits) is issue #20, which planned.md P-PR-1 links; not here.

## D32: The sections of a reading list are free-form
- Decision: the author names sections and sets the reading order; the program has no built-in section names; one level. Type: decision. Source: decisions.md:1327-1329, 1335.
- Status: Accepted 2026-12-12; built.
- Why: the author knows which order makes the code easiest to read (e.g. authentication then front end, or entry point to storage). Type: reason. Source: decisions.md:1331-1333.
- What would change it: nothing foreseen.
- Alternative: built-in priority categories (the author knows the order better). Source: decisions.md:1346-1347.

## D33: An item the owner added is the owner's
- Decision: an item the owner added stays until the owner removes it; an agent's new list replaces agents' items and keeps the owner's with their check-offs; where both name the same place there is one entry, still the owner's. Type: decision. Source: decisions.md:1363-1367.
- Status: Accepted as built.
- Why: amending or a new revision could silently drop an item the owner added. Type: reason. Source: decisions.md:1358-1361.
- What would change it: none stated.
- Alternative: an agent's list replaces the whole list (drops the owner's items). Source: decisions.md:1358-1361.

## Considered and left out
- Fields outside the five, folded or dropped: D4 what it protects against (folded into Why); D18 reasons for the built additions (defaults, equal emphasis, one reading rule, check-offs do not wake the agent: code); D21 reasons for re-queueing and pins, delegated answers and costs (code, crates/core/src/reviews.rs); D22 costs and the repository-shows-waiting-reviews join (code, client/src/App.tsx); D25 mapping of *resolved* to D21's history (code); D31 requirements (folded into Decision; no token lookup is planned.md P-PR-1); D32 applying it (section names carry no rank, colour or policy: see report).
- decisions.md:167-171 question text: folded into the decision line.
- decisions.md:183-199 gate exit conditions and edge cases: carried by agents.md item 29.
- decisions.md:207-213 hook coverage: carried by agents.md item 29a; hosted-CI sentence kept as D4's "what would change it".
- decisions.md:800 `r` opens options: code (client).
- decisions.md:947, 949 statuses as stored, withdrawn vs closed: code (crates/core/src/schema.sql `ended`, crates/core/src/reviews.rs).
- decisions.md:936-941 delegated answers: code (crates/core/src/reviews.rs; `record_review_decision` in crates/server/src/operations.rs).
- decisions.md:989-990 thread storage detail: code (crates/core/src/schema.sql).
- decisions.md:994-995 reading lists in both uses: product, using.md.
- decisions.md:1011-1053 D23 whole entry: history; its reasons are carried in D4 (1025) and security.md 16 and 18.
- decisions.md:1116-1117 question for the submitting agent is a comment: carried in D16 (assistant spec).
- decisions.md:1125-1126 exploring as a resolvable item: open question already in roadmap.md (Exploring row).
- decisions.md:1299-1311 D31 proposed form: unbuilt; issue #20 states it and planned.md P-PR-1 links it.
- decisions.md:1322-1323 D31 open (existing comments, timing): roadmap.md holds it.
- decisions.md:1335-1351 D32 shape and details: code (client reading list; review-model rules in code).
- decisions.md:1375-1377 D33 missing-file state: code (crates/core/tests/review.rs).

Handoffs: merged into the target specs.
