# Spec: docs/roadmap.md

**Purpose.** What works today (in one screen, pointing to `using.md`), what is next, and the questions
still open for the owner. No milestones, spikes or history.

**Projected lines:** about 85 (heading and intro 4, "Today" 12, "Next" 28, "Open questions" table 30,
links 3). Sources are at b7d8fa01. Code checks done for this spec are named in brackets.

## Sections and items

### Intro (2 lines)
- One line: this page separates what is built from what is not; decided commitments for unbuilt work are
  in `planned.md`; the MVP was issue #1 (closed), its acceptance flow is `make acceptance`. — product —
  roadmap.md:3-9

### Today (about 10 lines, five bullets, one line each, link to `using.md` for detail)
- Review: submit a snapshot or comparison from an agent or the CLI; read sections, check off, comment,
  publish held feedback, respond with the revision's choices; switch whether the agent waits; revisions
  carry check-offs and threads; compare with an earlier revision; the gate checks the reviewed tree. —
  product — roadmap.md:11-15; review-model.md:697-699 [interdiff built: client/src/App.tsx "Previous
  revision", operations.rs `compare` takes a revision number]
- Explore: open a repository or plain directory; search, follow names, peek, where used, documentation on
  pointing (D35); comparisons in Git repositories; repository reading lists and comments. — product —
  roadmap.md:16-21
- Agents in the window: any agent can show locations, run a tour, annotate, start a discussion. — product
  — roadmap.md:19-21
- Run locally: desktop app and browser share client and daemon; grammars and the offline reference (Python,
  Go, Rust, JavaScript family) are built in; parser navigation gives a jump, a ranked list or nothing and
  cannot prove every binding. — product — roadmap.md:22-25
- Snapshots are kept: commits pinned under `refs/review-master/`; captured working-tree files kept in the
  daemon's store, no Git commit made. — product — roadmap.md:26-30
- Desktop notification when a review arrives. — product — roadmap.md:189-190 [built: client/src/App.tsx
  `new Notification`]

### Next (about 26 lines; one line each; each links to `planned.md`, an issue, or nothing)
Group A, decided (details in `planned.md`):
- The built-in assistant (chat panel, asking in place, selectors, connections). — unbuilt — roadmap.md:32-33,
  248-260; assistant.md (whole) [no provider or chat code in crates/ or client/src; only registry keys
  `assistant.*` in crates/server/src/settings/registry.rs]
- Voice dictation. — unbuilt — roadmap.md:261-262; voice.md:1-9
- Reviewing a pull request: issue #20. — unbuilt — roadmap.md:303; decisions.md:1289-1323
- Precise navigation: a supplied SCIP index, issue #260; found indexes, an offer to build one, a live language
  server. — unbuilt — roadmap.md:271-273; code-intelligence.md:936-1025
- Go to implementation. — unbuilt — code-intelligence.md:932-934; ui.md:608
- The symbols list (owner's, D15). — unbuilt — ui.md:610-648; decisions.md:570 [no client code]
- Comments and questions on rendered Markdown. — unbuilt — roadmap.md:32, 210; ui.md:443-446

Group B, wanted, design not settled (one line each, no detail):
- Folding at the target and folding unchanged functions. — unbuilt — ui.md:375, 383, 918; code-intelligence.md:276
- Hide whitespace-only changes. — unbuilt — ui.md:374, 383; code-intelligence.md:220-221, 228
- Collapse generated files, lock files and binaries by default. — unbuilt — code-intelligence.md:220-221, 228-229
- A changed-symbol outline per file. — unbuilt — code-intelligence.md:278-280
- Moved-block detection. — unbuilt — code-intelligence.md:238-239; roadmap.md:274
- Suggested changes in comments: a comment carries a replacement for the anchored lines, the agent applies it. —
  unbuilt — review-model.md:628-629; roadmap.md:274
- Rebindable keys (every action is already a named command). — unbuilt — roadmap.md:222-223; ui.md:906
- A searchable settings page. — unbuilt — roadmap.md:224-225; ui.md:898 (detail is configuration's)
- Rules for notifications. — unbuilt — zero-setup.md:257
- Starting the daemon from a service manager. — unbuilt — zero-setup.md:238-243, 252
- Signed installers and automatic updates. — unbuilt — roadmap.md:33, 275
- Callbacks for orchestrators. — unbuilt — roadmap.md:276
- PSR-4 paths from `composer.json` (PHP). — unbuilt — code-intelligence.md:1068 (handoff: the PHP language page
  owns the row; roadmap carries only this one line or nothing)

### Open questions (table: question, link; about 20 rows, one line each)
Drop the "Needed by" column (milestone names are gone).
- Changing code from inside: is it wanted? → planned.md D14 section. — decision — roadmap.md:285; decisions.md:518-546
- Plain click to follow a name, as a setting to try? (D15) — decision — roadmap.md:287; decisions.md:596
- Without a pointer: is a reading mode needed for off-screen rows and screen-reader key conflicts? (D15) —
  decision — roadmap.md:288; decisions.md:594
- Claude Code's terms and the lock-down: can removing provider keys coexist with "sign-in not restricted"? (D10)
  — decision — roadmap.md:289; decisions.md:390-392
- Other machines: remote review or review of cloud agents' work? — decision — roadmap.md:290
- Language list: which languages beyond the ten sampled should be evaluated against the bar? — decision —
  roadmap.md:291
- Retention: a default age limit for history entries? (D21) — decision — roadmap.md:292
- Assistant history: are conversations kept with the review, and for how long? — decision — roadmap.md:293;
  assistant.md:286, 543
- How much of a review goes in the assistant's prompt up front versus through tools (settle by measurement). —
  decision — assistant.md:544-545
- Voice scope: read answers aloud too? — decision — roadmap.md:294; voice.md:7-8
- The assistant and the few settings that run code or send data (D12 open point). — decision —
  decisions.md:474-487; assistant.md:366-371
- Hosting service: write comments or approvals back to a pull request, show its existing comments? → issue #20
  "Not decided". Merge roadmap rows 295 and 303 into one. — decision — roadmap.md:295, 303
- Several reviewers: is one human permanent? — decision — roadmap.md:296
- Exploring: should an exploration ever be resolved? (D25) — decision — roadmap.md:297
- May an agent rewrite the note on an owner's item? (D33) — decision — roadmap.md:298; decisions.md:1370-1372
- File filters and pickers: keep the current defaults? (D30, D29) One row, no restated defaults. — decision —
  roadmap.md:299-300
- Summary box: open on the first visit? (D26) — decision — roadmap.md:301
- Keys and wording: `Shift-e`, `i`, "vs". — decision — roadmap.md:302
- Processes running as you: is stating the limit enough? (link security.md) — decision — roadmap.md:304
- Selectors: the owner has not settled the name. — decision — assistant.md:341

## Considered and left out
- roadmap.md:35-55 — history (original plan diagram, milestone numbering, M4/M7 dropped); D34 holds scope.
- roadmap.md:56-60, 90-97, 117-120, 143-158 — history: spikes never run, spike 2 and 4 superseded by D1/D2 and
  the built store.
- roadmap.md:61-89 — spike 1 design. The open part (a larger study against language servers on fresh code) is
  stated by issue #55; the indexer survey moves to planned.md item P-NAV-7. Rest is history/speculative.
- roadmap.md:98-116 — renderer must-haves: kept requirement, but it belongs on `requirements.md`. Handoff H1.
- roadmap.md:121-142 — spike 3 plan. The per-client isolation, terms and cost checks are carried in planned.md
  (assistant, P-AST-9/10); tokens per hour of waiting and wait-length per client are built questions (D6 built,
  `docs/agents.md` owns wait limits); rest history.
- roadmap.md:159-165 — toolchain rule duplicates AGENTS.md "Development" and `docs/zero-setup.md`'s requirement.
- roadmap.md:166-247 — M1-M3 lists: built (history). Unbuilt residue carried in "Next" (rebindable keys,
  settings page, symbols list, folding, rendered-Markdown comments).
- roadmap.md:199-201, 227-230, 245-246 — M1-M3 "Done when": met (issue #1 closed).
- roadmap.md:232-233 — D1 shell decided; decision page holds it.
- roadmap.md:264-267 — M5 "Done when": carried in planned.md P-AST-14.
- roadmap.md:286 — "Where q goes": answered by D27 ("A box never changes what it is"; replaces D16's proposal).
- roadmap.md:305 — desktop shell details "still proposed": D1 is accepted; nothing left for the owner here.
- roadmap.md:299-300 detail — the current filter and picker defaults are restated from code (client/src/Explorer.tsx,
  client/src/Selectors.tsx); the question stays.
- voice.md, assistant.md, offline-reference.md, extensibility.md rows — see planned.md's list (one list for both
  pages, not repeated here).

## Handoffs
- H1 → `requirements.md` (viewer area): what the code renderer must do — the target under the pointer, correct
  through wrapped lines, tabs, non-ASCII, combining characters, right-to-left text, split view and removed
  lines, while scrolling, while an answer streams in above, and through a resize; a blurb under any line;
  selection and copy across off-screen rows; search in the file; wrapped lines; unified and split view;
  measured on 500, 5,000 and 20,000-line files for paint, cold paint, scroll and pointer-move frame times in
  Chromium, Firefox, WebKitGTK and Safari; checked with a screen reader and keyboard alone. — requirement —
  roadmap.md:98-116 (owner listed it as kept)
- H2 → the PHP language page (#275): "Resolving PSR-4 paths from `composer.json` is planned." — unbuilt —
  code-intelligence.md:1067-1070
