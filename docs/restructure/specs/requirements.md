# Spec: docs/requirements.md

**Purpose.** Requirements a change must keep, with the reason, by area, where the code and tests
do not already state them. **Projected lines: ~85** (25 items, 1–3 lines each, plus 7 headings
and an opening paragraph). The ~200 guess in the layout is too high once security, budgets,
priorities and scope live on their own pages and AGENTS.md "The design" is linked, not restated.

Sources are at `b7d8fa01`. Item format: what to state — type — source.

## Opening paragraph (3–5 lines)

1. This page holds requirements only the documents state. The design requirements in AGENTS.md "The design" (snapshot not diff D13, answers set by the submission D18, zero setup, settings registry, MCP and CLI parity, D17, D19, budgets as requirements) are linked from here, not repeated. Security requirements are on `security.md`, budgets on `budgets.md`, priorities and scope on `overview.md`. — reference — AGENTS.md "The design"; overview.md:30-50, 250-306

## Out of the box

This section replaces the old `zero-setup.md` as the anchor AGENTS.md and CLAUDE.md link to
(`docs/zero-setup.md`); the lead must repoint that link (see Handoffs).

2. Every feature has a default that works with no configuration; a feature that cannot work without setup must justify itself here, and its setup is one step. Link AGENTS.md for the rule and the regression clause; state only the "one step" and "justify itself here" parts. — requirement — zero-setup.md:9-11, 316-317
3. Nothing to declare: a person never tells it what language a repository uses, where its source roots are, or how it builds. — requirement — zero-setup.md:19-20
4. No project toolchain at run time: the installed app needs Git 2.36+ and nothing else from the project's world; you can review Java on a machine that never had a JDK. Link AGENTS.md (it states the toolchain rule); keep only the Java example if the writer needs one line of illustration, otherwise link only. — requirement — zero-setup.md:15-18

## Reviews

5. Review Master never infers an action from an option's id, label or position; the description says what happens next, and the gate compares ids. Reason: the same label (`ship`) means different things on two reviews, so only the caller knows what a choice means. Link D18. — requirement + reason — review-model.md:326-334; decisions.md:200-205
6. No part of a review depends on an agent being present; waiting is private to the caller. Reason: a person reads and answers whether or not the submitting agent is still running. — requirement — review-model.md:275-277
7. A snapshot with omissions, unavailable bytes or raw filtered changes cannot satisfy the gate. Reason: an approval must cover every byte that will ship. (No test pins this; the writer may note it as a requirement for a test.) — requirement + reason — review-model.md:161

## Reading is never disturbed

8. The content you are reading never changes under you: a new revision arriving mid-review shows a notice and you switch when you choose. — requirement — review-model.md:544-546
9. A live update leaves a response you are typing, code focus and scroll position alone. — requirement — ui.md:120-122
10. Nothing takes focus from a field you are typing in (a reply arriving, a notice appearing). Reason: single letters are commands on the code, so stolen focus turns typed text into commands. — requirement + reason — ui.md:971-975
11. The code does not move under the pointer: when something is inserted above (a reply, a blurb, a growing answer, a layout setting) or rows change height (resize, font, streaming, image load), the row under the pointer stays where it is on screen. — requirement — ui.md:504-511 (marked proposed there; writer checks which parts are built, see final report)
12. Every action is reachable from the command palette whatever happens to its key. Reason: in a browser tab some keys belong to the browser and not every browser lets a page take them. — requirement + reason — ui.md:954-958

## The code renderer

Decision: the renderer list fits here. It is what a change to the renderer (or a switch to the
D2 fallback, read-only CodeMirror 6) must keep, and D2's "what would change it" depends on it.
The measurement matrix goes to `budgets.md` (Handoffs).

13. Intro line: these are acceptance items for the custom renderer (D2), not things to find out later; link D2. — reason — decisions.md:130-133; roadmap.md:92-96
14. The target under the pointer is found correctly through wrapped lines, tabs, non-ASCII text, combining characters, right-to-left text, split view and removed lines; it stays correct while scrolling, while an answer streams in above it, and through a resize; it is found in the time of a frame on every kind of row. — requirement — roadmap.md:107-112; decisions.md:132-133
15. A blurb opens under any line. — requirement — roadmap.md:109
16. Selection and copy work across rows that are not rendered. — requirement — roadmap.md:109-110; decisions.md:130-131
17. Search in the file, wrapped lines, unified and split view. — requirement — roadmap.md:110; decisions.md:131
18. Usable with the keyboard alone and with a screen reader (link D15). — requirement — roadmap.md:115-116; decisions.md:131-132

## Navigation

19. Jump only on what the code says; a match by name alone always shows a list, even with one entry, and says it may be incomplete while indexing runs. Reason (D3): a tool that sometimes jumps to the wrong place without saying so would not be trusted. Link D3. — requirement + reason — code-intelligence.md:561-564; decisions.md:159-160
20. For a name from a library, the useful answer is "defined outside this repository"; a jump to a local namesake misleads. — requirement + reason — code-intelligence.md:1119-1121
21. Bar for calling a language first class, as a table: wrong jumps under 1% of jumps made; jump rate reported with no bar; for repository names, correct definition jumped to or first in list ≥85%, jumped to or in first five ≥95%; for outside names, reported as outside or clearly marked best-match list ≥90%. Omit the 50 ms lookup row (it is on budgets.md). — requirement — code-intelligence.md:1123-1131
22. What makes the bar able to fail: errors counted over jumps, not identifiers (else refusing to jump passes); the sample must support the claim (no wrong jump in 200 shows only <1.5%; under 1% needs ≥300 jumps with none wrong), so the first 200 per language find failure kinds and the sample widens before a first-class claim; where a language server's answer is in doubt a person decides; references and go to implementation are measured separately, with no threshold yet. A language that misses the bar is not listed first class, still gets tier 0, and the UI does not push the optional tiers. Drop "after an outside review" provenance. — requirement + reason — code-intelligence.md:1134-1149

## Settings

23. Keys are stable because agents and files refer to settings by key: a renamed setting keeps working as an alias and `rvw config` says what it became. Not built yet: the registry's `aliases` field (crates/server/src/settings/registry.rs:15) holds search words, not old keys. (Removal reporting is built, layers.rs "unknown setting"; leave it to the code.) — requirement + reason — configuration.md:449-451

## Agent interface

24. Plain tool calls only: the design does not depend on server-to-client notifications, sampling or any optional MCP feature, because client support for them varies. — requirement + reason — mcp-api.md:35-36

## The assistant (one line, built features)

25. With no assistant connection everything else works; the location list, find references and search never depend on the assistant. — requirement — assistant.md:418-419

(Item count: 25, of which items 13–18 may be written as one list.)

## Considered and left out

Every map row of kind `requirement` (57) not carried here, plus the other candidates weighed.

- overview.md:30-34, overview.md:35-37, overview.md:38-44, overview.md:45-50 — priorities: carried by `overview.md`; D17 part also AGENTS.md.
- overview.md:250-255, overview.md:256-278, overview.md:279-282 — performance budgets and what client/idle-memory budgets count: carried by `budgets.md`.
- overview.md:299-306 — out-of-scope list: carried by `overview.md` (and D34, AGENTS.md opening).
- overview.md:324-329, overview.md:330-338, overview.md:349-351, overview.md:352-355 — security rules: carried by `security.md`.
- zero-setup.md:1-6 — page intro "requirement of the same rank as speed": duplicate of AGENTS.md and overview.md priorities.
- zero-setup.md:7-23 — carried as items 2–4 except "Few controls, good defaults" (duplicate of overview.md priority 3 "Minimal").
- zero-setup.md:245-263 — setup inventory table: defaults are product → `using.md` (setup); proposals in it are undecided or in `planned.md`. Handoff.
- zero-setup.md:277-284 — assistant off until connected: carried by `security.md` (planned assistant).
- zero-setup.md:311-319 — keeping it true: AGENTS.md (regression clause) and desktop/acceptance.mjs state it; navigation accuracy line is item 21–22.
- configuration.md:59-62 — no hard-coded tunables: duplicate of D19's table ("timings, limits, thresholds… are configuration") and AGENTS.md registry bullet.
- configuration.md:158-164 — keys write-only and bound to an address: carried by `security.md`.
- configuration.md:204-207 — stricter repository policy wins: carried by `security.md` (repository settings file item).
- configuration.md:408-412 — what is not configurable: D19 (decisions) and AGENTS.md "Keep mechanism and behaviour apart".
- configuration.md:447-451 — carried as item 23.
- code-intelligence.md:65-67 — nothing may assume a comparison exists: AGENTS.md / D13.
- code-intelligence.md:371-379 — 50 ms fetched lookup: `budgets.md` (duplicate of overview.md:267).
- code-intelligence.md:510-521 — tier-0 limits and incomplete marking: code states them (crates/server/src/navigation.rs MAX_COST, crates/intelligence/src/navigation/extract.rs:385; fixtures all.def.skipped-file-marks-side-incomplete, all.imp.incomplete-index-downgrades; tests in crates/server/tests/navigation_sources.rs). Unseen-overload limit: per-language pages if anywhere.
- code-intelligence.md:561-565 — carried as item 19.
- code-intelligence.md:1042-1050 — level definitions (Highlight/Navigate/First class): `planned.md` with the language goals, or `parser-support.md` if #275 defines levels. Handoff.
- code-intelligence.md:1051-1059 — language goals: Kotlin, Swift, Ruby, Zig, Lua (Navigate) → `planned.md` (confirmed in Handoffs); built highlight/Markdown rows → `parser-support.md`.
- code-intelligence.md:1060-1062 — C# and PHP must still meet the bar: follows from items 21–22; per-language detail → parser-support/csharp.md, php.md.
- code-intelligence.md:1119-1122, code-intelligence.md:1123-1133, code-intelligence.md:1134-1146, code-intelligence.md:1147-1149 — carried as items 20–22 (the 50 ms row goes to `budgets.md`).
- decisions.md:130-134 — carried as items 13–18.
- decisions.md:318-323 — hardened Git: carried by `security.md`.
- decisions.md:359-373 — D10 checks before a client option ships: lock-down testing carried by `security.md`; terms check stays with D10 (`decisions/assistant.md`); cost measurement → `budgets.md` never-measured list or D10.
- decisions.md:723-732 — guidance tests: stay in D17 (`decisions/principles.md`); AGENTS.md links D17.
- decisions.md:843-855 — contract vs configuration line: stays in D19 (`decisions/principles.md`).
- extensibility.md:36-42 — keep the store/Git boundary where it serves code workflows: AGENTS.md "Keep the existing boundary…" states it.
- offline-reference.md:200-205 — ordinary navigation stays when card checks give up: test crates/server/src/navigation.rs `rust_string_methods_keep_navigation_when_an_extra_source_exceeds_the_budget`; Rust-prelude part → parser-support/rust.md (Handoff).
- review-model.md:161 — carried as item 7.
- review-model.md:283-287 — policy-required blocking cannot be lowered: test crates/rvw/tests/lifecycle/mode.rs `mode_uses_saved_rules_and_repository_answers_even_for_older_documents`; the reason (a review keeps the rules it was submitted under) is D12's "what is kept instead".
- review-model.md:371-374 — `review.require_read`: test crates/core/tests/review.rs `policy_precedes_defaults_and_requires_reading_for_every_answer` and the registry row.
- review-model.md:418-421 — status does not follow Git: D21 states it.
- review-model.md:544-546 — carried as item 8.
- review-model.md:609-612 — model text never presented as typed by you: carried by `security.md` (planned assistant); code crates/core/src/model.rs Author assistant_drafted.
- roadmap.md:98-116 — capability list carried as items 14–18; method and measurement matrix → `budgets.md` (Handoff); spike framing is history.
- ui.md:504-512 — carried as item 11.
- ui.md:971-976 — carried as item 10.
- ui.md:1024-1025 — cold-link budget and its reason: `budgets.md`.
- viewer-api.md:164-168 — text nodes for repository strings: carried by `security.md`; peek/history sentence is client code (client/src/viewer).
- assistant.md:343-356 — assistant may/may not: carried by `security.md`.
- assistant.md:415 — key never reaches the web client: carried by `security.md`.
- assistant.md:416-420 — "no provider, everything works" carried as item 25; code-leaves-machine and off switch → `security.md`.
- assistant.md:447-465 — lock-down list: carried by `security.md`.
- voice.md:61-64 — voice settings list: speculative until voice is built and declared in the registry → `planned.md` (voice) if kept at all.
- voice.md:92-103 — voice privacy: carried by `security.md`.
- Other candidates weighed: review-model.md:114-119 resolve-once (test `snapshots_remember_the_ref_git_resolved_at_capture`); review-model.md:426-432 history kept, nothing removed by default (D21 table, registry default); review-model.md:676-682 check-offs carry by content (test `rebase_maps_read_ranges_and_threads_but_changed_content_resets`); ui.md:92-102 notification permission never requested (desktop/test.mjs:527); ui.md:1021-1023 target by arithmetic (client/src/viewer/render.ts); mcp-api.md:28-34 idempotency and state-is-truth → `agents.md` rules across tools.

## Handoffs

- **planned.md** — confirm: Kotlin, Swift, Ruby, Zig and Lua as Navigate-level goals, with the level definitions (Highlight: highlighting; Navigate: definitions by scope and name, find references, go to implementation, outlines; First class: plus import resolution and the bar in requirements.md). Folding, outlines and go to implementation are unbuilt. — unbuilt — code-intelligence.md:1042-1055
- **planned.md** — first-class goal for Rust, TypeScript/JavaScript, Python, Go, C/C++, Java, C#, PHP: none yet meets the bar (requirements.md items 21–22); link there. — unbuilt — code-intelligence.md:1053-1054, 1060-1061, 1113-1116
- **budgets.md** — how viewer budgets are measured: time to paint (warm and cold page load), frame times scrolling and moving the pointer, on 500, 5,000 and 20,000-line files, in Electron and in Chromium, Firefox, WebKitGTK and Safari on macOS. Writer decides whether the browser list is still a requirement now that the shell is Electron (browser use remains via `rvw open --browser`). — budget — roadmap.md:112-115
- **using.md** (setup) — the no-setup defaults a person meets: languages detected by name/extension/first line, unknown as plain text; naming a subdirectory registers the worktree root; agent token generated and never seen; settings need no file. — product — zero-setup.md:247-262
- **parser-support/rust.md** — exhausting a reference-card budget leaves Rust preludes uncertain across the side; ordinary navigation stays. — row — offline-reference.md:200-205
- **Lead: AGENTS.md / CLAUDE.md** link `docs/zero-setup.md` ("See docs/zero-setup.md" twice). The layout drops that page; repoint to `requirements.md#out-of-the-box`.
