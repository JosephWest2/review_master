# Spec: docs/using.md

**Purpose.** What a person can do today, area by area, in a few bullets each: what, not how.
`docs/restructure/example-using.md` is the page; this spec follows it, one item per bullet, with
sources. **Projected lines:** 155 (`wc -l` of the example). 56 items plus the intro.

`?` in the app lists every command and its key, so the page names only the keys a reader needs to
find their way (`?`, `l`, `x`, `r`, `c`, `g`); every other command is named by what it does. Every
item was checked against `client/src` or `crates/`; where a source calls a built feature proposed,
the page states it as built (noted **drift**). Nothing under "Not built" is written in present tense.
Sources are at b7d8fa01.

## Intro
- What you can do today; `?` lists every command and key; decided unbuilt work is `planned.md`. —
  product — `ui.md:961-962`

## 1. Getting started
1. Install with `make desktop-install`; the window pairs itself before any client is registered. —
   `zero-setup.md:26-28, 136-139`
2. `rvw install` registers the MCP server in the clients it finds; `--dry-run`; `rvw uninstall`.
   **drift:** source says proposed. — `zero-setup.md:45-58`, `mcp-api.md:1196-1199`
3. `rvw .`, `rvw <path>[:line]`, `--at`/`--compare` open a repository; plain directory without
   comparisons; subdirectory; linked worktrees separate. — `ui.md:201-204`, `mcp-api.md:1178-1193`;
   `crates/rvw/src/main.rs:193,470`
4. `rvw open [review]`, `--browser`; a review link in a paired browser opens in the window; closing
   the window leaves the daemon. — `zero-setup.md:144, 154-159`; `desktop/main.cjs:124,157`
5. Pairing file by hand, Snap/Flatpak; pair again after revoking or 30 idle days; `rvw sessions`. —
   `zero-setup.md:104-108, 254`, `mcp-api.md:1197-1198`
6. `rvw stop`; data directory location; backup keeps `-wal`/`-shm`. — `zero-setup.md:204-214, 224-229`
7. Port taken: `rvw config set server.port=0`. — `zero-setup.md:205-207`, `mcp-api.md:570-573`

## 2. The launcher, queue and history
8. `l` opens the launcher: all repositories, agents beside repositories, sort, filter, search, who
   asked. — `ui.md:87-88, 92-94, 117`; `client/src/Launcher.tsx`
9. Queue and **Resolved**; reopen; close yourself. — `ui.md:94-97`, `review-model.md:393-398`
10. Answering leaves the queue with undo; a revision returns it; replies only mark history; nothing
    follows Git. — `review-model.md:400-411, 418-420`
11. A new blocking review shows a notice, and a desktop notification if already permitted. —
    `ui.md:99-101`

## 3. Reviewing
12. Header: title, *Blocking*, *Summary*, answers; *Summary* offers the mode change unless policy
    requires blocking. **drift:** built (`client/src/Answers.tsx`). — `ui.md:45-52, 60-64`,
    `review-model.md:260-264`
13. Reading list: sections and order, file, ranges, check, threads, note above the code, read count.
    — `ui.md:65-67, 228-230, 240-242`
14. `x` checks off and moves on; the eye hides checked items; a check is "read", agents see counts.
    — `ui.md:245-247, 254-255`, `review-model.md:307-311`
15. Curated list; explorer marks unlisted changes; plus button; your additions survive. —
    `ui.md:249-251, 263-266`, `review-model.md:187-199`
16. Respond with a button or `r` and a number; required reading; close without answering; a coding
    agent can answer for you. — `ui.md:270-280, 273-274`, `review-model.md:341-344`
17. *Record response* undo window (`review.undo_ms`, 15 s); then answer, note and held comments go
    together. — `ui.md:282-287`
18. *Revision*, notice on a newer one, answering an older one; *Previous revision* and *Submitted*.
    **drift:** `review-model.md:697-699` calls interdiff unbuilt; built (`client/src/App.tsx`). —
    `ui.md:117-121, 196-199`, `review-model.md:502-506`
19. Any other comparison in a review; where a comment made there anchors. — `ui.md:204-209`

## 4. Reading code
20. Two pickers; *None*; *Working tree*, branches, revisions, *Saved working tree*, typed revisions.
    — `ui.md:140-189, 196-197`
21. No review open: same layout, waiting reviews and the repository list. — `ui.md:215-223`
22. Whole-file diff, word marks; split, changes only, wrap; `viewer.default_layout`. —
    `ui.md:358-363, 367-380`
23. The strip: colours, marks, click, drag. — `ui.md:78-79, 394-405`
24. Files outside the change, banner; symlinks listed, not opened. — `ui.md:420-422`,
    `overview.md:378-379`; `crates/rvw/tests/lifecycle/viewer.rs`
25. Markdown rendered or source, switchable; Mermaid local; same rendering for summaries and notes;
    links and images inert. — `ui.md:426-441, 448-449`, `code-intelligence.md:323-325`
26. Reading without a mouse; screen readers. — `ui.md:385-392, 979-988`

## 5. Pointing and navigating
27. No text cursor; the target; selection. — `ui.md:458-466, 470-475`
28. `g`; *Peek definition*; *Where used*, changed files first; review and exploring. —
    `ui.md:527-533, 588-594`; `client/src/Follow.tsx:257-269`
29. The card on pointing; `viewer.signature_delay_ms`; **Scoped**, **Resolved**, **Best matches**;
    an outside name shows its import. — `ui.md:534-540, 571-583`, `code-intelligence.md:918-928`
30. Offline cards by language; bundled Python source. — `offline-reference.md:3-7, 30-36`,
    `ui.md:584-587`
31. Back and Forward restore the view. — `ui.md:595-603`
32. Reading while indexing; progress; incomplete index marked. — `ui.md:604-606`,
    `code-intelligence.md:515-517`

## 6. Searching and the explorer
33. Search in the file and the snapshot; scope; case, whole word, regex. — `ui.md:617-618, 623-628`
34. Fuzzy file finder, changed first; go to a line. — `ui.md:619-621`
35. Explorer: every file, status letters, listed dot, reveals the open file. — `ui.md:291-303`
36. *Filter*: Include, Exclude, Contains, Lacks, Changed only. **drift:** source says proposed;
    built (`client/src/Explorer.tsx`). — `ui.md:309-334, 338-349`
37. Location list over the code; stepping; *Earlier lists* (eight). — `ui.md:654-658, 672-674`

## 7. Commenting
38. `c` at a line or selection; closing the box (Escape, close, a click outside) keeps the draft; file and
    review comments. — `ui.md:694-704, 732-733`; `client/src/comments/Blurb.tsx` `close`
39. Thread markers, live replies; **Resolve**/**Reopen** for you and agents. — `ui.md:702-703,
    724-728, 754-757`
40. Comments reach the agent as you post them; *Hold until I publish*. — `ui.md:706-708, 716-722`,
    `review-model.md:547-551`
41. A coding agent can send the author a question. — `ui.md:711-713`
42. With no review open, a comment belongs to the repository and follows its quote. **drift:**
    source says proposed; built. — `ui.md:782-784`, `review-model.md:633-642`

## 8. Agents in your window
43. An agent shows a file, a list with reasons, or a tour. — `assistant.md:3-13`, `ui.md:766-773`
44. It sets pickers and filters and sees your view. — `assistant.md:60-66`, `ui.md:351-354`
45. Annotations in named sets, shown or hidden; stale ones in the footer. — `assistant.md:83-101`,
    `ui.md:775-780`
46. Ask for a reading list while exploring, or start one. — `review-model.md:219-225`
47. Everything shown names its agent and session. — `assistant.md:71-72`

## 9. Settings
48. The gear; *Appearance*; *Rubric and policy*; amber gear. — `ui.md:861-894`,
    `configuration.md:415-416`
49. Everything else by asking an agent or `rvw config`; notices with **Undo**. —
    `configuration.md:6-10, 98-101, 149-157, 222`
50. The settings file and hand edits; repository defaults in `.review-master/`. —
    `configuration.md:193-195, 226-228, 246-248`

## 10. Limits you can meet
Lead line: `rvw config search git` lists the limits you can change.
51. Search: 4,096-byte query, 100,000 matches per file, 10,000 lines across files, 30 s. —
    `viewer-api.md:44, 59-62`, `ui.md:634`; `crates/server/src/viewer/search.rs`
52. Markdown over 1 MiB opens as source. — `ui.md:448-450`, `viewer-api.md:264-265`
53. A commented selection quotes up to 64 KiB. — `ui.md:500-501`
54. Word marks drop over 8 KiB or 512 tokens. — `viewer-api.md:133-134`, `ui.md:364-365`
55. Plain text over 1 MiB or a 16 KiB line; `Large` working files. — `code-intelligence.md:132-134,
    250-252`
56. Diagrams that cannot be drawn stay as source. — `code-intelligence.md:315-318`, `ui.md:440-441`

## Not built (not written in present tense)

The decided ones are items in the `planned.md` spec (asking in place, chat, selectors, dictation,
symbols list, go to implementation, Markdown blocks and links); the folding, whitespace, settings
page and key-binding ones are `roadmap.md` lines; the rest are proposals and go nowhere.

`q`, the chat panel, selectors (`ui.md:793-848`, `assistant.md:268-342`); dictation (`ui.md:850-857`);
symbols list and symbol finder (`ui.md:620, 637-650`); whitespace and fold toggles
(`ui.md:374-375, 383, 918`); go to implementation (`ui.md:608`); commenting on rendered Markdown
blocks (`ui.md:443-446`); repository links, images and tags in Markdown
(`code-intelligence.md:301-306, 319-321`); the code-reading tools for outside agents
(`assistant.md:74-79`); removing history entries (`review-model.md:430-431`); a settings editor
(`configuration.md:437-445`); custom key bindings (`ui.md:906`). Proposals only: a setting turning
outside-agent moves into a notice (`assistant.md:58-59`); a tour leaving its reasons as annotations
(`assistant.md:110-111`); generated-file collapsing (`code-intelligence.md:228-229`, a `roadmap.md`
"Next" line).

## Considered and left out

In the earlier spec, cut to match the example (the code answers them, or `?` and the command list do):
- Keys beyond the six named: `i`, `j`/`k`, `b`, `d`, `Shift-d`, `s`, `z`, `y`, `m`, zoom, `[`, `v`,
  `w`, Ctrl/Cmd-click, Alt-Left/Right, `Ctrl-f`, `Ctrl-Shift-f`, `Ctrl-p`, `Ctrl-g`, `e`, `Shift-e`,
  `F8`, `Shift-F8`, `Ctrl-Enter`, Escape, `n`, `Ctrl-,`, `p`, `Ctrl-Shift-p`, Cmd on macOS —
  `client/src/App.tsx` command list, shown by `?`.
- "Nothing to set up" (language detection, generated token, no file needed) — code
  (`crates/intelligence` language detection; `crates/server/src/settings/registry.rs` defaults).
- Review and item links stay valid while the port does (`mcp-api.md:564-569`) — code.
- A second launch raises the window (`desktop/main.cjs`) — code.
- Note bar click to expand, a missing target keeps its checkbox, equal emphasis of answers, *Back to
  repository*, base-side names stay in the base, *More uses*, homonyms in Where used, what the parser
  follows, Escape dismissing the list, **Read threads**/**Next thread**, draft surviving a reload,
  palette hiding a set, `rvw config get` naming the layer, an invalid file keeping the previous
  values — UI detail the code and desktop tests state.
- Limits: 64 targets per list (`viewer-api.md:210`), skipped files and 1,024 imports marking an index
  incomplete and the 1 GiB estimate (`code-intelligence.md:510-520`, `measurements.md:660-665`; code
  `crates/server/src/navigation.rs` `MAX_COST`), a call through a base type opening the base
  declaration (`measurements.md:930-932`) — cut to match the example; the caps are code, and the
  reader sees the incomplete mark (item 32).

Rows of the sources not carried:
- `ui.md:92-102` notification permission never requested — code (`desktop/test.mjs:527`).
- `ui.md:117-123`, `504-512`, `954-959`, `971-976` — in the `requirements.md` spec.
- `ui.md:180-185`, `401-408`, `484-503`, `571-577`, `660-671`, `1010-1020` — code states them
  (`desktop/exploration.mjs`, `client/src/viewer/paint.ts`, `desktop/selections.mjs`,
  `client/src/Follow.tsx`, `desktop/comments.mjs`, `desktop/scroll.mjs`).
- `ui.md:678-689` why a custom viewer — D2. `ui.md:759-765` questions in another colour — unbuilt.
- `ui.md:1024-1025` cold-link budget — `budgets.md` spec.
- `review-model.md:114-119`, `371-374`, `426-432`, `544-546`, `676-682` — `requirements.md` spec or
  its left-out list (tests named there).
- `review-model.md:283-287` policy-required blocking — `agents.md` 9b; `326-335` options never
  interpreted — D18 and D4; `609-612` authorship — `planned.md` P-AST-13; `418-421` — D21.
- `review-model.md:128-134` review with no base — `AGENTS.md` and D13.
- `review-model.md:152-157`, `644-651` repository writes — `security.md` 13.
- `review-model.md:161` gate eligibility — `requirements.md` 7, linked from `agents.md` 29.
- `review-model.md:173-184` order is the reading order — D32.
- `review-model.md:205-216`, `229-235`, `365-370`, `592-598`, `694-696` — code and tests
  (`coverage_advice_can_be_silenced_separately_in_both_interfaces`,
  `owner_removes_repository_item_and_check`, `invalid_kind_data_and_options_are_rejected_without_events`,
  `surviving_anchors_move_and_only_changed_addressed_threads_auto_resolve`, `crates/git/tests/snapshots.rs`).
- `review-model.md:275-277` nothing depends on an agent being present — D24.
- `configuration.md:59-62`, `408-412` — D19 and `AGENTS.md`; `447-451` — `requirements.md` 23.
- `configuration.md:98-106` undo refused after a later change — `agents.md` 24.
- `configuration.md:158-164` write-only keys, `193-200`, `383-395` — `security.md` 28, 15, 16.
- `configuration.md:184-192`, `201-203`, `208-221` layer order and saved policy details — code
  (`crates/server/src/settings/layers.rs`, `settings/tests.rs`).
- `configuration.md:375-382` path limits — `agents.md` 41.
- `zero-setup.md:1-23`, `311-319` — `requirements.md` spec and `AGENTS.md`; `245-263` setup
  inventory — code defaults; `277-284` assistant off until connected — D12.
- `zero-setup.md:178-198` file and header limits — internal; code (`crates/rvw/src/daemon.rs`).
- `measurements.md:851-853` C# overloads — the parser-support-rows spec.
- `registry.rs:298-310` `viewer.fold_unchanged`, `viewer.split.sync_scroll` declared and unread — not
  features (folding is a `roadmap.md` line).
- `offline-reference.md` Rust and Python binding rows and card budgets — the #275 language pages or
  code (`crates/server/src/navigation/rust_sources.rs`); `200-205` — a test.
- `viewer-api.md:7-16`, `116-128`, `153-168`, `242-255` path keys, text nodes, inert Markdown —
  `security.md` 19, 20, 24; `256-265` Markdown parser limits beyond 1 MiB — code
  (`crates/server/src/viewer/markdown.rs`).

Handoffs: merged into the target specs.
