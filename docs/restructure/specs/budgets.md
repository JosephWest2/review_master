# Page spec: docs/budgets.md

**Purpose.** Every performance budget, with its latest number, date and commit, plus the budgets never measured. It replaces `docs/measurements.md` and the budget table in `docs/overview.md`. `desktop/acceptance.mjs` reads it.

**Projected lines:** about 70 (6 intro, 6 method, about 24 for the main table, 6 for the second table, 6 for unmeasured, 14 for the accuracy bar, plus headings). That is well under the layout's guess of 120 because history, diagnostics and the regression tables all go.

**This group changes code.** `desktop/acceptance.mjs` changes (section B), and so do `AGENTS.md` and `README.md` (section C). It is not a documents-only change, so it goes through a pull request and needs `make acceptance` to pass. The rule that documents-only changes go straight to `main` does not apply.

Sources are at b7d8fa01. "meas" means `measurements.md`, "ov" means `overview.md` and "ci" means `code-intelligence.md`. A77 means commit a77cdb08 (#78, 2026-12-13): every line of meas that the main table draws on was written in that commit (checked with `git blame`). The measured build is the head of #78 before the squash, which was not recorded, so the merge commit is the commit to cite.

## A. Page sections and items

### 1. Opening (no heading, 3–4 lines)
- These are the targets for a desktop machine and snapshots of up to 50,000 files. AGENTS.md "The design" already says budgets are requirements and a change affecting one needs a measurement, so link it and do not restate it. Type: requirement. Source: ov.md:250-254 and ov.md:35.
- CI runs the behavioural tests with no wall-clock threshold, because timing depends on the machine. Numbers come from runs on one machine, recorded here. Type: reason. Source: ui.md:1041-1046.

### 2. Method (one paragraph of at most 6 lines, plus a one-line pointer to the harness)
- The setup: Linux release builds on an Intel Core i5-13600KF (20 threads, 31 GiB, NVMe) and Chrome at 1440×900 and about 60 Hz, with other work sometimes overlapping. Type: budget (method). Source: meas.md:24-30. No host names.
- The two trees: Git `effcdde3`, 4,879 files ("about 5,000"), and Rust 1.82 `f6e511ee`, 49,312 files ("about 50,000"). The viewer runs add three controlled files: 5,000-line C or Rust files, 20,000-line files and a 2,000-line Markdown file. Submission adds 20 files of 250 lines. Type: budget (method). Source: meas.md:32-42.
- Times are **median / p95 / maximum** in milliseconds unless stated otherwise. The p95 is nearest-rank. "Cold" means a fresh application cache, with the OS file cache left alone. Paint means the browser's Element Timing, not display scanout. Type: budget (method). Source: meas.md:44-50.
- The pointer to the harness, in one line: `make acceptance`, `RVW_MEASURE_CLIENT=1 make desktop-test` (`desktop/measure.mjs`) and the navigation example `crates/server/examples/navigation.rs`. Write the link from `docs/` as `../crates/...`. Type: budget (method). Source: meas.md:52-62 and ui.md:1035-1040.

### 3. Measured budgets (one table)
Columns: `| Budget | Target | Git | Rust | Misses, Git / Rust | Measured |`. Git and Rust hold median / p95 / max with no thousands separators inside a triple. The Measured cell is `2026-12-13, a77cdb08` unless noted otherwise. Each row is one item of type budget:

| Row name (first cell, exact) | Target | Git | Rust | Misses | Source |
| --- | --- | --- | --- | --- | --- |
| Open a link from a chat window, client not loaded | 500 ms to paint (each click opens a new tab) | 197.05 / 423.20 / 3556.80 | 217.85 / 343.60 / 349.20 | 1 / 0 | ov.md:265; meas.md:79; reason in ui.md:1024-1025 |
| Open a prefetched file from the reading list | 50 ms to paint | 19.30 / 44.80 / 51.20 | 19.50 / 39.60 / 76.20 | 1 / 1 | ov.md:258; meas.md:80 |
| Open a cold 5,000-line file | 150 ms to paint | 73.05 / 148.70 / 170.10 | 114.25 / 183.50 / 203.60 | 1 / 5 | ov.md:259; meas.md:81 |
| Open rendered Markdown, 2,000 lines | 150 ms to paint | 71.00 / 130.50 / 163.70 | 112.80 / 192.00 / 210.30 | 1 / 5 | ov.md:264; meas.md:82 |
| Mark matches in a 20,000-line file | 50 ms from the keystroke | 24.66 / 43.92 / 53.31 | 29.06 / 72.91 / 227.88 | 1 / 4 | ov.md:263; meas.md:83 |
| First snapshot search result | 200 ms | 60.90 / 82.20 / 93.00 | 93.75 / 135.30 / 720.30 | 0 / 1 | ov.md:269; meas.md:84 |
| Scroll a 20,000-line file | No frame over 16 ms of main-thread work; no blank rows | 2.90 / 9.57 / 25.23 | 3.16 / 9.68 / 18.94 | 2 / 3 of 720 | ov.md:260; meas.md:188,195-197 |
| Mark the code under the pointer | Next frame, no request | 1.45 / 5.29 / 19.42 | 1.30 / 1.47 / 1.73 | 9 / 0 of 120 | ov.md:261; meas.md:252,256-258 |
| Open a comment blurb at the pointer | Next frame | 11.64 / 17.64 / 28.64 | 8.39 / 15.27 / 15.77 | 0 / 0 | ov.md:262; meas.md:253,256-258 |
| Show an agent's location list | 100 ms from the tool call to the list on screen | 18.20 / 33.39 / 47.21 | 13.88 / 21.25 / 47.47 | 0 / 0 | ov.md:271; meas.md:254,263,742-744 |
| Build the index cold, seconds | 10 s (5,000 files) / 90 s (50,000 files), UI not blocked | 1.68 / 3.46 / 3.54 | 7.01 / 8.77 / 10.83 | 0 / 0 | ov.md:272-273; meas.md:472,467-468,750 |
| Resolve every identifier in a 5,000-line file | 20 ms, off the first-paint path | 9.73 / 13.33 / 21.01 | 5.03 / 7.44 / 7.83 | 1 / 0 | ov.md:268; meas.md:473 |
| Ready definition jump, key to DOM | Next frame, no request | 1.50 / 5.20 / 13.00 | 1.30 / 4.50 / 7.10 | 0 / 0 | ov.md:266; meas.md:475,481 |
| Fetched definition list, key to presentation | 50 ms at p95 | 36.70 / 41.20 / 67.20 | 36.50 / 49.10 / 108.90 | p95 met on both | ov.md:267, ci.md:371-372; meas.md:477,484 |
| Submit 20 files and 5,000 changed lines | 1 s | 86.92 / 92.91 / 455.54 | 355.24 / 394.87 / 403.23 | 0 / 0 | ov.md:270; meas.md:675,750 |
| Idle daemon memory | Under 50 MB | 28.90 MB | 30.69 MB | 0 / 0 | ov.md:274; meas.md:676 |

Notes under the table (at most 5 lines in all):
- Scroll is held to main-thread processing per frame, because a 60 Hz display presents every 16.67 ms even for a blank page. No row was missing in 720 samples per tree. Type: reason. Source: meas.md:777-779 and meas.md:180-184,196-197.
- The location-list row is the viewer's share of the assistant's budget. It runs over MCP `show` with no model, and the provider's time before the tool call is outside the budget. Type: budget. Source: ov.md:271 and meas.md:246-248,742-744.
- Idle memory means the daemon alone, 75 s after the in-memory index was released (the next navigation request rebuilds it). The ignored test `navigation_idle_memory` in `crates/rvw/tests/lifecycle/viewer.rs` asserts the bound. Type: requirement (definition). Source: ov.md:279-281 and meas.md:679-680.

### 4. Budgets measured once (a small table with the same Measured column, or two lines)
- **Client JavaScript at startup, compressed.** Target: under 200 KB. Latest: 65,537 bytes at gzip level 9, `2026-12-15, 5d2ecaa5`. It counts the startup bundle and leaves out Electron, CSS, separately loaded frames and the server binary. Type: budget. Source: ov.md:277,279; meas.md:697-698 (latest; it supersedes meas.md:726-728's 49,775 and meas.md:321's 61,443); definition at meas.md:727-728.
- **Setup from install to first review.** Target: one command, `rvw install`, with no configuration. Checked on every CI run by `make acceptance` (`desktop/acceptance.mjs`). It has a pass result, not a number. Type: budget. Source: ov.md:276; meas.md:731-739.

### 5. Not yet measured
- **Dictation.** First partial text 500 ms after you start speaking, with a local provider. Unmeasured because voice is not built. Type: unbuilt budget. Source: ov.md:275; meas.md:741.
- **Fixed desktop hardware.** Nothing in this table has been timed on macOS hardware. macOS CI runs the workflows without timing them. Type: budget. Source: meas.md:29-30,776,787-789. (This is a single clause. Cut it if the executing agent judges it obvious.)

### 6. Navigation accuracy bar (proposed)
The bar a language must meet to be called first class. Its status is proposed (ci.md:1134). The sample so far is pooled across ten languages, so no language has yet been measured against it.
- The bar: wrong jumps under 1% of jumps made; the share of identifiers that jump at all is reported, with no bar; for names defined in the repository, the right definition is jumped to or listed first in at least 85% of cases, and jumped to or in the first five in at least 95%; names defined outside are reported as outside, or shown as clearly marked best matches, in at least 90%; the warm lookup time is the fetched-list row above. Type: budget (proposed). Source: ci.md:1123-1133.
- Counting rules that make the bar able to fail: the error rate is counted over jumps, not over all identifiers; showing under 1% takes at least 300 jumps per language with none wrong; references, and go to implementation when it exists, are measured separately with no threshold yet. Type: requirement. Source: ci.md:1134-1146.
- Latest pooled sample, `2026-12-13, a77cdb08`: 368 hand-checked uses on changed lines in ten languages gave 172 direct jumps with 0 wrong. 244 of 265 in-repository names (92%) were first and 260 (98%) were in the first five. 60 of 103 external names (58%, under the 90% bar) were flagged. Type: budget. Source: meas.md:637-644.

## B. desktop/acceptance.mjs

**(a) What it asserts today** (lines 459-496, test "The measurement report covers both repository sizes", step 11). It reads `docs/measurements.md` relative to the cwd, which is the repo root under `make acceptance`, and asserts:
1. `/\b5,?000\b/` and `/\b50,?000\b/` both occur.
2. `/percentile|p95/i` occurs.
3. `/\bmiss(?:ed|es)?\b/i` occurs.
4. Among lines starting with `"| "`, for each of these 15 names the **first** line starting with `| <name>` contains exactly **two** matches of `\d+(?:\.\d+)? \/ \d+(?:\.\d+)? \/ \d+(?:\.\d+)?`: "Open link", "Prefetched file", "Cold 5,000-line file", "Rendered Markdown", "Mark in-file matches", "First search result", "Presentation interval", "Pointer movement", "Comment blurb", "MCP location list", "Build index", "Resolve whole file", "Ready jump", "Fetched list, key to presentation", "Submit 20 files". ("Presentation interval" is the 60 Hz display interval in the scroll table, meas.md:189, not the processing time the budget is about.)
5. `/\| Idle daemon RSS \|[^|]+\| [\d.]+ MB \| [\d.]+ MB \|/` occurs.
6. `/Initial JavaScript was [\d,]+ bytes/` occurs. Today this matches the stale sentence at meas.md:726, which says 49,775 bytes. The latest figure is 65,537 (meas.md:697-698).

**(b) What it must change to.** The table in A.3 is the shape I recommend. It serves readers first, and the script follows it:
- Path: `readFileSync("docs/budgets.md", "utf8")`. Rename the test to something like "The budgets page records both repository sizes" and keep the step-11 comment.
- Keep assertions 1–3. The method paragraph has "about 5,000" and "about 50,000", the conventions line has "p95", and the column header has "Misses".
- Replace the metric list with the A.3 row names: "Open a link from a chat window", "Open a prefetched file", "Open a cold 5,000-line file", "Open rendered Markdown", "Mark matches in a 20,000-line file", "First snapshot search result", "Scroll a 20,000-line file", "Mark the code under the pointer", "Open a comment blurb", "Show an agent's location list", "Build the index cold", "Resolve every identifier", "Ready definition jump", "Fetched definition list", "Submit 20 files". The two-triples check stays as it is. No row name may be a prefix of an earlier row's name, and the list above meets that. The Target, Misses and Measured cells must not contain an `a / b / c` triple: "1 / 0", "10 s ... / 90 s" and "2 / 3 of 720" are each two numbers, so they are safe.
- Replace 5 with `/\| Idle daemon memory \|[^|]+\| [\d.]+ MB \| [\d.]+ MB \|/`.
- Replace 6 with a row check such as `/\| Client JavaScript at startup[^|]*\|[^|]+\| [\d,]+ bytes/`. If section 4 is two lines rather than a table, use `/Client JavaScript[^\n]*?[\d,]+ bytes/`.
- Recommended addition, which enforces the owner's rule: each of those rows must also match `/\| \d{4}-\d{2}-\d{2}, [0-9a-f]{7,40} \|\s*$/`, so a number cannot land without its date and commit.
- Nothing else in `desktop/` reads the file. `desktop/measure.mjs` and `desktop/scroll.mjs` measure but read no documents.

**(c) Other files that read or link `measurements.md` or the overview budget anchor** (HEAD of docs/restructure-plan; all must point at `docs/budgets.md`):
- `AGENTS.md:8` says "results are in `docs/measurements.md`". `AGENTS.md:189` says "Performance budgets in `docs/overview.md` are requirements". Both change to `docs/budgets.md`, and AGENTS.md is the CLAUDE.md symlink target. Commit this with the cut.
- `README.md:110` ("measured performance and limitations") and `README.md:122` (the documents table row).
- Docs being rewritten in this cut, whose replacement pages must link `budgets.md` and not the old anchors: overview.md:11,124,214,227,253; roadmap.md:8,59,288,291,83; decisions.md:6,102,135,162; code-intelligence.md:926,1073,1114; zero-setup.md:318; mcp-api.md:579 (`overview.md#performance-budgets`); docs/README.md:30,116-117. `docs/restructure/*` are plan files and can be left alone.
- No Rust, client, Makefile, CI workflow or script reads either path (`git grep` across crates, client/src, desktop, scripts, .github and the Makefile).
- Outside the repo: issue #1's "Done when" may name `docs/measurements.md`. Check it, and mention the rename in the pull request.

## C. Considered and left out
- meas.md:3-20 (summary and summary table): duplicates the table; meas.md:16's "under 50 KB" is stale.
- meas.md:86-136 (where the time went, the #57 Markdown before/after, streaming decode, variation between runs): diagnostics and run history. Issue #47 and PR #57 hold them.
- meas.md:98-103 and ci.md:80-83 (no-hit Contains scan, 223/733 ms): it has no budget, because a full scan has no first result.
- meas.md:137-175 (instrumented store-stage table): diagnostics; issue #47.
- meas.md:189-191 (presentation and animation-frame intervals, intervals over 16 ms): display cadence, not the budget. See the scroll note.
- meas.md:199-240 (delayed pages, sustained scrolling, read-ahead before/after, harness history): history. The read-ahead is in the client code and pinned by `desktop/scroll.mjs`.
- meas.md:259-268 (startup repeat, MCP max 81.39, file-tree page size of 4,096): the latest table row supersedes them, and the page size is in code.
- meas.md:269-299, 300-328 and 579-589, 626-634 (hover card paint and presentation tables, #192 formatting, method-card pointer runs): they fit the pointer budget ("next frame, no request") but are per-feature before/after runs. The main pointer row carries the budget.
- meas.md:321-327 (JS 59,374→61,443 and Electron launch 421→440 ms): superseded by 65,537 (5d2ecaa5), and the source says the launch figures were inconclusive.
- meas.md:329-384 (synthetic excerpt-attachment sets and 1,024-import overflow): fix costs and regression history. The import limit is a limit a reader meets; see the handoffs.
- meas.md:385-449 (excerpt coverage, card timing fixes): regression history, now covered by desktop tests.
- meas.md:450-462, 489-557 (other runs, concurrent builds, keypress timing, schedules, close/open list): diagnostics; issue #47.
- meas.md:474 and 677 ("Resolve and encode" and peak daemon RSS of 145.92/806.22 MB): no budget.
- meas.md:558-578, 590-625 (offline Rust method cards: synthetic 5,000-file index 158.65 ms, resolve 3.04 ms, later 5-run medians of 1.06 s / 5.54 s index and 5.50 / 3.78 ms resolve, 51cb8579): later numbers, but medians only, from 5 runs or synthetic workloads. I kept the a77cdb08 triples, which are the latest full run on the reference trees. This is flagged as a judgement call.
- meas.md:646-659 (100 small examples, PR #51 and issue #55 pointers): diagnostic set; the pooled 368-use sample is the one kept.
- meas.md:660-666 (20 skipped Rust files, 1 MiB, NUL, parser limits, UTF-16 overload): this duplicates the limits in ci.md:510-520 (handed off with them).
- meas.md:679-685 (glibc 1 MiB trim threshold): the code states it (daemon startup) and `navigation_idle_memory` tests it.
- meas.md:688-695 (D1 Electron startup of 245 ms, 487.9 MiB, 111 ms handoff): no budget ("desktop runtime measured separately", ov.md:281). It is evidence for D1, so it is handed off.
- meas.md:699-706 (Mermaid frame bytes and drawing times): no budget.
- meas.md:708-724 (D2 renderer evidence, Orca focus trials): handoff to decisions and roadmap.
- meas.md:729 (binary of 38.17 MB): no budget.
- meas.md:731-739 (setup, describing the acceptance test): reduced to the one setup line in A.4. The test itself is the code.
- meas.md:746-789 (misses and next steps): the misses are in the Misses column. The next steps are proposals tracked in issue #47 and do not belong on a budgets page. meas.md:767-770's 25.37 ms Rust miss came from a separate 40-file run during builds, which is history.
- meas.md:791-815 (empty Find canvas before/after, #188): fix history. The code and the desktop tests hold it.
- meas.md:816-1123 (navigation regression tables and prose): regression history. PR #278's navigation fixtures cover the cases (see the map notes). meas.md:851-853 and 930-932 are limits, handed off.
- ov.md:256-278 (the budget table itself): every row is carried in A.3, A.4 or A.5. None is dropped.
- ci.md:68-79 (search measurements, a8f1771b, 2026-12-12): superseded by meas.md:83-84 (a77cdb08, 2026-12-13).
- ci.md:371-372 (the 50 ms single lookup): duplicates the fetched-list row (listed as its source).
- ci.md:1111-1118 (Measuring it intro, the link to the spike design): history and pointers.
- ci.md:522-525 (heap trim, `navigation_idle_memory`): the code states it. The test is named in the idle note.
- ui.md:1003-1032 (how it stays fast) and 1033-1051 (benchmark mechanics): the code states it (`desktop/measure.mjs`, `desktop/scroll.mjs`). Only the CI-has-no-threshold reason is kept (A.1).
- roadmap.md:82-83 (the spike pass bar): history. It points at the accuracy bar and budgets, which are kept here.
- decisions.md:102 and 135 (D1/D2 "what would change it" cite the budgets): owned by the decisions pages, which link here.
- zero-setup.md:183-193 (descriptor budget, private connection 500 ms, public 5 s): internal or agent-facing limits, not performance budgets. See the handoffs.
- assistant.md:545 and voice.md:58 ("settle by measurement"): open questions with no budget. They belong to planned.md (handoff).

## D. Handoffs
- **planned.md (assistant).** The provider's time before a tool call has no budget and is measured per model when the assistant is built. Type: unbuilt. Source: ov.md:271 and meas.md:742.
- **planned.md (precise navigation tiers).** A language that misses the accuracy bar is not listed as first class, still gets the parser tier, and is labelled best matches more often; the UI does not push optional tiers. A wider study includes library identifiers, and for those the right answer is "defined outside this repository". Link the bar in budgets.md and do not restate it. Type: requirement. Source: ci.md:1119-1122,1147-1149.
- **decisions/platform.md (D1).** The desktop shell costs about 245 ms of cold start and about 488 MiB of summed working sets on Linux; keeping indexing in the daemon lets a browser use the client without Electron. One line, if the decision needs its evidence. Type: reason. Source: meas.md:688-695.
- **decisions/reading.md (D2, D3).** D2: tests copy exact source across 20,000 lines in both layouts. D3: the 368-use sample had no wrong direct jumps. Link budgets.md#navigation-accuracy-bar-proposed rather than copying the numbers. Type: decision. Source: meas.md:708-711,637-640.
- **roadmap.md (open questions).** Screen-reader focus: Orca needed one to three Escapes before Home reached the code (issue #39), and VoiceOver is untested. Type: unbuilt. Source: meas.md:713-724.
- **using.md (navigation limits).** Files over 1 MiB, with NUL bytes or invalid UTF-8, or over parser limits are skipped, and the index is marked incomplete. Over 1,024 imports in a file, coverage is reported incomplete. A virtual call opens the declaration in the lexical base class, not the override. Where inheritance could change the overload, C# offers a list. Type: limit. Source: meas.md:660-665, meas.md:383, meas.md:930-932, meas.md:851-853 (canonical statement at ci.md:510-520). The C# item goes to the C# #275 page as a row if it is language-specific.
- **agents.md (limits).** Private connections get 500 ms each for headers and body, and public headers get 5 s. Owned by the agents/security spec, listed only so the budgets page does not absorb them. Type: limit. Source: zero-setup.md:191-193 and mcp-api.md:116.
