# Spec: docs/using.md

**Purpose.** What a person can do today, area by area, in a few bullets each: what, not how.
**Projected lines:** about 170 (83 items; the example draft came to 161 lines for 78 items). The layout's
guess of ~200 is high: the keyboard table, layout picture and interaction mechanics are answered
by the code (`client/src/App.tsx` command list, which `?` shows).

Every item below was checked against `client/src` or `crates/`. Items marked **drift** correct a
stale label in the source: write them as stated here, not as the source words them. Do not write
anything listed under "Not built" in present tense; it goes nowhere on this page.

## 1. Getting started

- Install from source with `make desktop-install` into a prefix and put its `bin` on PATH; the
  window pairs itself and can open a repository or review before any agent client is registered.
  Link README for steps. — product — `zero-setup.md:26-28`, `zero-setup.md:136-139`
- `rvw install` registers the MCP server in detected clients (Claude Code, Codex, Antigravity CLI,
  Gemini CLI) and pairs a browser; `--dry-run` shows the plan; `rvw uninstall` removes the entries.
  Name the clients only; the file table is in `crates/rvw/src/install.rs`. **drift:** source heading
  says proposed; built. — product — `zero-setup.md:45-58`, `mcp-api.md:1196-1199`
- `rvw .`, `rvw <path>[:line]`, `rvw <path> --at <rev> --compare <rev> [--browser]` open a repository (or a
  plain directory, without comparisons) like opening an editor; naming a subdirectory opens its
  repository with the explorer there. Linked worktrees are separate review scopes. — product —
  `ui.md:201-204`, `zero-setup.md:251`, `zero-setup.md:255`, `mcp-api.md:1178-1193`;
  `crates/rvw/src/main.rs:193,470`
- Nothing to set up: languages are detected by file name, extension or first line, and unknown
  files show as plain text; the agent token is generated and never shown; settings need no file.
  — product — `zero-setup.md:247-262`
- `rvw open [review]` opens the queue or a review in the running window, otherwise a paired
  browser; `--browser` always uses the browser. A second launch raises the existing window;
  a review link in a paired browser opens in the window. Closing the window leaves the daemon
  running. — product — `zero-setup.md:144`, `zero-setup.md:154-159`; `desktop/main.cjs:124,157`
- If the browser does not open, open the printed pairing file by hand; a Snap or Flatpak browser
  may not be able to read it. Pair again after revocation or 30 idle days; `rvw sessions` lists
  and revokes browser sessions (`--history` for ended ones). — product — `zero-setup.md:104-108`,
  `zero-setup.md:254`, `mcp-api.md:1197-1198`
- `rvw stop` stops the daemon; to back up or move the store, stop it and copy the private data
  directory with any `reviews.sqlite-wal`/`-shm` files kept beside it under their names. Say where
  the data directory is (XDG data home / Application Support). — product — `zero-setup.md:204-214`
  (location only), `zero-setup.md:224-229`
- If the port is taken, the daemon says so and `rvw config set server.port=0` recovers on a free
  port; after a port change, links and browser pairings are made again. — product —
  `zero-setup.md:205-207`, `mcp-api.md:570-573`
- Review and item links stay valid while the port does; an item link opens the file at its first
  range with its note. — product — `mcp-api.md:564-569`

## 2. The launcher, queue and history

- `l` or the top-left button opens the launcher over the window: reviews across repositories
  and agents beside repositories; newest first or oldest first; filter by repository and by
  blocking; search; each entry shows who asked and from which session. — product —
  `ui.md:87-88`, `ui.md:92-94`, `ui.md:117`; `client/src/Launcher.tsx`
- Pending reviews are the queue; answered, closed and withdrawn ones fold under **Resolved**.
  Reopen one as you left it; close a review yourself from the launcher. — product — `ui.md:94-97`,
  `review-model.md:393-398`
- Answering takes a review out of the queue at once (with undo); a new revision brings it back,
  marked as a revision; later agent replies only mark the history entry as having something new.
  Nothing moves because of Git (a merged or deleted branch). — product — `review-model.md:400-411`,
  `review-model.md:418-420`
- A new blocking review or revision shows an in-window notice with Open, and a desktop
  notification only if the browser already has permission. — product — `ui.md:99-101`

## 3. Reviewing

- The header shows the title, a *Blocking* mark only on blocking reviews, Settings, *Summary*
  and the review's answers as buttons; no counters, no "agent listening" indicator. — product —
  `ui.md:45-49`
- *Summary* opens the agent's summary at the top right. On the latest pending revision it offers
  *Make informational* / *Make blocking* (or shows the policy that requires blocking); an agent can
  change the mode too. **drift:** built (`client/src/Answers.tsx`). — product — `ui.md:50-52`,
  `ui.md:60-64`, `review-model.md:260-264`
- The note bar shows the open item's note above the code; click to expand a long note. — product —
  `ui.md:65-67`
- The reading list: items grouped in the author's sections and order, each with file, ranges,
  check state and open-thread count; selecting one opens the file at its first range; the header
  counts what you have read. — product — `ui.md:228-230`, `ui.md:240-242`
- `x` checks the current item off and moves to the next; `j`/`k` move between items; `b` returns
  to the current one; the eye hides checked items. A check-off means "read", not a verdict; the
  agent sees counts only. — product — `ui.md:245-247`, `ui.md:254-255`,
  `review-model.md:307-311`
- The list is curated: a changed file nobody listed is not in it; the explorer marks it. The plus
  button adds a path with optional ranges, section and note; you can remove your own additions,
  and an agent's replacement list keeps them. A missing target stays listed with its own
  checkbox. — product — `ui.md:249-251`, `ui.md:263-266`, `review-model.md:187-199`
- Respond with a header button or `r` then a number, with an optional note; each answer may say
  what the agent will do next; all answers have equal emphasis. If required reading is on, every
  item needs a check first; closing without answering is always possible. — product —
  `ui.md:270-280`
- *Record response* holds the answer for an undo window (15 s by default, `review.undo_ms`); when
  it ends, the answer, note and held comments reach agents together. — product — `ui.md:282-287`
- You can hand the decision to a coding agent ("approve it and close"); the summary shows which
  session recorded it. — product — `ui.md:273-274`, `review-model.md:341-344`
- Revisions: *Revision* chooses which submission to read; a newer revision arrives as a notice and
  you switch when you choose; you can still answer an older one. Choosing an earlier revision in
  *Compare with*, or *Previous revision*, shows what changed between submissions; *Submitted*
  restores both sides. **drift:** `review-model.md:697-699` calls interdiff unbuilt; this is it,
  built (`client/src/App.tsx` "Previous revision"). — product — `ui.md:117-121`, `ui.md:196-199`,
  `review-model.md:502-506`
- In a review you can look at any other comparison; check-offs and your answer stay tied to the
  submitted one, one click away. A comment made while looking elsewhere is anchored to the
  review's head or base when its line is there, otherwise to the file with the line quoted. —
  product — `ui.md:204-209`

## 4. Reading code

- One viewer, two pickers in the header: what you look at and what it is compared with (*None*,
  shown in a different colour from branch names, means no diff). Menus list *Working tree*, local
  branches and, in a review, earlier revisions; type to narrow or to enter a tag, commit or
  expression like `HEAD~1`. `d` hides and restores the comparison; `Shift-d` opens *Compare
  with*. Changing either keeps the file open at the same place. — product — `ui.md:140-189`
- In a review, *Saved working tree* is the snapshot taken at submission; *Working tree* follows
  edits on disk. — product — `ui.md:196-197`
- With no review open the layout is the same with less: no answers, the explorer, and where the
  reading list would be, the reviews waiting on this repository and any repository reading list.
  Opening a review from there stays in the window; *Back to repository* restores your place. —
  product — `ui.md:215-223`
- With a comparison the default is the whole file with changes inline, changed words marked;
  `s` split view, `z` changes only, `y` wrap (remembered by the browser). Each review opens in
  `viewer.default_layout`. — product — `ui.md:358-363`, `ui.md:367-380`
- The right-hand strip shows the whole file: green for changes, amber for the requested ranges,
  plus comment and annotation marks; click to jump, drag to scroll. — product — `ui.md:78-79`,
  `ui.md:394-405`
- Files outside the change open in the same viewer at the snapshot you came from, with a banner.
  Symlinks are listed in the explorer but do not open. — product — `ui.md:420-422`,
  `overview.md:378-379`; `crates/rvw/tests/lifecycle/viewer.rs`
- Markdown opens rendered when there is nothing to compare and as highlighted source when there
  is; `m` switches. Fenced Mermaid diagrams are drawn locally, with *Diagram source*, *Fit width*
  and *Enlarge*. Summaries, notes, comments and annotations render the same way. Links show their
  destination as text; images show their description. — product — `ui.md:426-441`,
  `ui.md:448-449`, `code-intelligence.md:323-325`
- Without a mouse: keyboard jumps set the target; Up/Down move by line, Left/Right through names,
  Shift selects lines; copy keeps the original line endings. Screen readers hear the active row's
  side, line and text. — product — `ui.md:385-392`, `ui.md:979-988`
- Zoom with `Ctrl-+`, `Ctrl--`, `Ctrl-0` in the desktop app (browser zoom in a tab); `[` toggles
  the left panel. — product — `ui.md:124-129`

## 5. Pointing and navigating

- There is no text cursor: the code under the pointer (token, line, enclosing function) is the
  target, shown as you move; keys act on it. A selection is the target while the pointer is on
  it. Each target has a side (base for removed lines in unified view, the column in split). —
  product — `ui.md:458-466`, `ui.md:470-475`, `ui.md:493-499`
- `g` or Ctrl/Cmd-click goes to the definition, `v` peeks below the line, `w` lists syntactic
  uses (changed files first, *More uses* for the next page). The same commands work in a review
  and while exploring. Where used lists uses with the same spelling, narrowed to its scope for a
  local, so homonyms appear and an import alias can hide a use. — product — `ui.md:527-533`,
  `ui.md:588-594`, `code-intelligence.md:929-930`, `code-intelligence.md:910-911`
- Pointing at a resolved name shows a documentation card: signature, how it was found, owner,
  path and the attached comment. `viewer.signature_delay_ms` (0 by default, up to 10 s) delays
  it. — product — `ui.md:534-540`, `ui.md:571-573`
- The parser follows locals, functions, types with distinct names, and imports; `x.load()` gives
  a list; generated code and dependencies outside the snapshot are not seen. Answers carry a
  badge: **Scoped** and **Resolved** open a single answer directly; **Best
  matches** always asks you to choose. A name defined outside the repository shows the import or
  a description of the built-in. — product — `ui.md:578-583`, `code-intelligence.md:918-928`
- Offline reference cards cover Python built-ins, Go predeclared identifiers, Rust primitives and
  JavaScript standard globals, with the bundled version shown; for four Python functions `v` and
  `g` open bundled source read-only. Name the languages, not counts (the catalog states them). —
  product — `offline-reference.md:3-7`, `offline-reference.md:30-36`, `ui.md:584-587`
- Back and Forward (Alt-Left/Right, mouse buttons, the browser's own) restore comparison, layout,
  scroll and the name you followed. A name on the base side stays in the base snapshot. — product
  — `ui.md:595-603`, `ui.md:950-952`
- You can read while indexing runs; a request that needs the index shows progress, a lookup that
  falls back to name search says the list may be incomplete, and an incomplete side is marked. —
  product — `ui.md:604-606`, `code-intelligence.md:563-564`, `code-intelligence.md:515-517`

## 6. Searching and the explorer

- `Ctrl-f` searches the open file (marks in code and strip; Enter/Shift-Enter step); `Ctrl-Shift-f`
  searches every file of the snapshot, whether or not it is checked out, into the location list,
  optionally only changed files or one directory; options for case, whole word and regular
  expression; both ignore case by default. — product — `ui.md:617-618`, `ui.md:623-628`
- `Ctrl-p` finds a file by fuzzy name, changed files first; `Ctrl-g` goes to a line. — product —
  `ui.md:619-621`
- The explorer shows every file of the snapshot (a commit exactly, a working tree minus ignored
  files), with status letters and changed-file counts in a comparison and a dot for listed files;
  opening any file reveals it. `e` reveals the current file. — product — `ui.md:291-303`
- *Filter* (or `Shift-e`) narrows the tree with Include and Exclude (regular expressions on the
  path), Contains and Lacks (text in the file), and Changed only in a comparison; they combine,
  and the button counts active filters. **drift:** source labels details proposed and `Shift-e`
  proposed; both built (`client/src/Explorer.tsx`, `App.tsx:976`). — product — `ui.md:309-334`,
  `ui.md:338-349`
- The location list shows definitions, uses, search results and agents' lists over the code
  without moving it; `F8`/`Shift-F8` step through it; Escape or close dismisses it; *Earlier
  lists* recalls up to eight previous lists. — product — `ui.md:654-658`, `ui.md:672-674`

## 7. Commenting

- Point at a line (or select text) and press `c`; write in your own words, no category;
  `Ctrl-Enter` posts, `Escape` keeps the draft (it survives a reload in that tab). Comments can
  also go on a whole file or the review. — product — `ui.md:694-704`, `ui.md:732-733`
- Threads show as markers beside their lines, never between them; pointing previews, clicking
  opens over the code; agent replies arrive live. — product — `ui.md:702-703`, `ui.md:754-757`
- In a review, comments reach the submitting agent as you go; *Hold until I publish* (in
  **Feedback** in the footer) keeps them private until **Publish** or until your answer is
  delivered. **Read threads** and **Next thread** go through conversations. — product —
  `ui.md:706-708`, `ui.md:716-722`, `review-model.md:547-551`
- **Resolve** and **Reopen** on a published discussion; an agent can do either, and its session is
  shown. — product — `ui.md:724-728`
- You can ask a coding agent to send the author a question on selected code; it appears under that
  agent's session. — product — `ui.md:711-713`
- With no review open, `c` works the same: the comment belongs to the repository, goes out at
  once, and the next agent working there picks it up; it follows its quoted text across
  snapshots. **drift:** source says proposed; built. — product — `ui.md:782-784`,
  `review-model.md:633-642`

## 8. Agents in your window

- Any agent you are talking to, in another window, can show you places: open a file at lines, a
  list of places with a reason each, or a tour with narration per stop (`F8` continues). It acts at
  once; lists do not move the code and moves go into jump history. Choosing a file yourself while
  its `show` loads cancels the jump. — product — `assistant.md:3-13`, `assistant.md:55-58`,
  `ui.md:766-773`, `mcp-api.md:885-890`
- It can set the two pickers and the explorer filters while you look, and see what you are
  looking at (file, visible lines, selection, target, filters), so "explain this" means the code
  under your pointer. — product — `assistant.md:60-66`, `ui.md:351-354`
- Annotations: notes an agent leaves on code, in named sets, shown as markers; `n` shows or hides
  all, the palette hides or steps through a set; notes that can no longer be verified are in the
  footer. Everything shown names its agent and session. — product — `assistant.md:83-101`,
  `ui.md:775-780`, `assistant.md:71-72`
- Ask an agent for a reading list of a repository while exploring ("show me how sessions
  expire"); or add the first item yourself to start one. — product — `review-model.md:219-225`

## 9. Settings

- The gear (in a review, a repository or the launcher) or `Ctrl-,` opens Settings. *Appearance*:
  code font (five bundled fonts or the system monospace), ligatures, six colour schemes, *Reset
  appearance*; applies to open readers and across repositories. — product — `ui.md:861-880`,
  `configuration.md:415-416`
- In a review, *Rubric and policy* shows the read-only rules saved with the selected revision; the
  gear turns amber for a repository policy change or a review warning. — product —
  `ui.md:884-894`
- Change anything else by asking a coding agent or with `rvw config` (`search`, `get`, `set`,
  `unset`, `log`, `undo`); open windows show who changed what with **Undo**. `rvw config get` says
  which layer a value came from. — product — `configuration.md:6-10`, `configuration.md:98-101`,
  `configuration.md:222`, `configuration.md:63-67`, `configuration.md:149-157`
- Your settings live in `review-master/config.toml` in the platform config directory; hand edits
  apply live and an invalid file keeps the previous values. A repository can set review defaults
  for everyone in `.review-master/` on its default branch. — product — `configuration.md:226-228`,
  `configuration.md:246-248`, `configuration.md:193-195`
- `?`, `p`, `Ctrl-Shift-p` or the footer button open the searchable list of commands and their
  keys. On macOS Cmd replaces Ctrl. — product — `ui.md:961-962`, `ui.md:966-967`

## 10. Limits you can meet

One short list. Numbers a person hits that are not settings; for the rest say "`rvw config search
git` lists the adjustable reader limits".

- Search: a query, and the explorer's Contains and Lacks text, up to 4,096 bytes; up to 100,000
  matches in a file and 10,000 matching lines across files; a 30-second deadline; the status shows
  skipped files and when a limit was hit. — limit — `viewer-api.md:44`, `viewer-api.md:50`,
  `viewer-api.md:59-62`, `ui.md:634`; `crates/server/src/viewer/search.rs`
- A Markdown file over 1 MiB, or past another rendering limit, opens as Source with the reason. —
  limit — `ui.md:448-450`, `viewer-api.md:239-240`, `viewer-api.md:264-265`
- A definition or uses list shows up to 64 targets. — limit — `viewer-api.md:210`
- A file that is skipped (over 1 MiB, NUL bytes, invalid UTF-8, past a parser limit) or has over
  1,024 imports leaves its side's index marked incomplete; so does a side past an estimated 1 GiB
  of index (`MAX_COST`, `crates/server/src/navigation.rs:24`). — limit — `measurements.md:660-665`,
  `measurements.md:383`, `code-intelligence.md:510-520`
- A call through a base type opens the declaration in the base class, not an override. — limit —
  `measurements.md:930-932`
- A commented selection can quote up to 65,536 bytes. — limit — `ui.md:500-501`
- Changed lines over 8 KiB or 512 tokens together keep line colour only (no word marks). — limit —
  `viewer-api.md:133-134`, `ui.md:364-365`
- Files over the parser ceiling (1 MiB, or a line over 16 KiB) show as plain text with a reason;
  large working files show with a `Large` notice and no diff. — limit —
  `code-intelligence.md:250-252`, `code-intelligence.md:132-134`
- A diagram that cannot be drawn, or is too large, stays as its source text. — limit —
  `code-intelligence.md:315-318`, `ui.md:440-441`

## Not built (do not write as current; source is present tense or "planned")

The decided ones are items in the `planned.md` spec (asking in place, chat, selectors, dictation,
symbols list, go to implementation, Markdown blocks and links); the rest are `roadmap.md` lines.

`q` asking in place, `Shift-q`, the chat panel `a`, selectors (`ui.md:793-848`, `assistant.md:268-342`);
dictation (`ui.md:850-857`); symbols list `o` and symbol finder (`ui.md:620`, `ui.md:637-650`);
Whitespace and Fold toggles and `f` (`ui.md:374-375`, `ui.md:383`, `ui.md:918`); go to
implementation (`ui.md:608`); pointing and commenting on rendered Markdown blocks (`ui.md:443-446`,
`code-intelligence.md:294-297`); repository-relative links, repository images and kept HTML tags in
Markdown (`code-intelligence.md:301-306`, `319-321`); a setting turning outside-agent moves into a
notice and the code-reading tool set for outside agents (`assistant.md:58-59`, `74-79`); removing
history entries and an age setting (`review-model.md:430-431`); a general settings editor
(`configuration.md:437-445`); custom key bindings (`ui.md:906`); a list or tour leaving its reasons
as annotations (`assistant.md:110-111`); generated-file collapsing (`code-intelligence.md:228-229`).

## Considered and left out

Requirement, decision and limit rows in the seven source documents not carried here. Rows
carried by another page's spec are noted with that page.

- `ui.md:92-102` notification permission never requested — code states it (`desktop/test.mjs:527`);
  also in the `requirements.md`/`security.md` specs. Product half carried in section 2.
- `ui.md:117-123` live update leaves typing, focus and scroll alone — in `requirements.md` spec
  (`ui.md:120-122`).
- `ui.md:151-171` *None* in a different colour — carried in section 4.
- `ui.md:180-185` a confirmed row keeps the snapshot — code states it (`desktop/exploration.mjs:437-474`).
- `ui.md:401-408` strip pixel clamps and overlap rule — code states it (`client/src/viewer/paint.ts:172`,
  `desktop/actions.mjs`); colours carried.
- `ui.md:484-503` side and selection rules — code states them (`desktop/selections.mjs`); the
  product half is carried in section 5.
- `ui.md:504-512`, `ui.md:971-976`, `ui.md:954-959` — in `requirements.md` spec.
- `ui.md:571-577` signature-delay read-failure rules — code states them (`client/src/Follow.tsx:65`,
  `desktop/navigation.mjs`); the setting is carried.
- `ui.md:660-671` list placement rules — code states them (`desktop/comments.mjs:435`,
  `desktop/actions.mjs`).
- `ui.md:678-689` decision: why a custom viewer — D2 holds it.
- `ui.md:759-765` "questions another colour" — unbuilt and undecided (questions are not built).
- `ui.md:1010-1020` read-ahead row counts and 1.4 s lead — code states it (`desktop/scroll.mjs`,
  `client/src/viewer/render.ts:440`); internal budget.
- `ui.md:1024-1025` cold-link budget and reason — in `budgets.md`/`requirements.md` specs.
- `review-model.md:114-119`, `283-287`, `326-335`, `371-374`, `418-421`, `426-432`, `544-546`,
  `609-612`, `676-682` — in `requirements.md` spec; product halves carried in section 3.
- `review-model.md:128-134` review with no base (D13 in user terms) — `AGENTS.md` and D13.
- `review-model.md:152-157` pinning refs are the only repository writes — in `security.md` spec.
- `review-model.md:161` gate eligibility — in `agents.md` and `requirements.md` specs.
- `review-model.md:173-184` order is the reading order — D32 holds it; product carried.
- `review-model.md:205-216` coverage advice private and switchable — code states it
  (`crates/rvw/tests/lifecycle/review.rs coverage_advice_can_be_silenced_separately_in_both_interfaces`).
- `review-model.md:229-235` ownership of repository lists — code states it
  (`crates/core/tests/review.rs owner_removes_repository_item_and_check`); product carried.
- `review-model.md:275-277` nothing depends on an agent being present — in `agents.md`/`requirements.md` specs.
- `review-model.md:365-370` option-list validation — code states it (`crates/core/tests/review.rs
  invalid_kind_data_and_options_are_rejected_without_events`).
- `review-model.md:592-598` automatic resolution of addressed threads — code states it
  (`surviving_anchors_move_and_only_changed_addressed_threads_auto_resolve`); setting `review.auto_resolve`.
- `review-model.md:644-651` nothing written to the repository for an exploration comment — code
  states it (`crates/git/tests/snapshots.rs standalone_items_and_quotes_read_only_their_paths_and_write_nothing`);
  covered by the `security.md` "only repository writes" item.
- `review-model.md:694-696` renames — code states it (named tests in `crates/git/tests/snapshots.rs`).
- `configuration.md:59-62`, `204-207`, `447-451` — in `requirements.md`/`agents.md` specs.
- `configuration.md:98-106` undo refused after a later change — in `agents.md`/`security.md` specs.
- `configuration.md:158-164` write-only keys — in `security.md` spec.
- `configuration.md:184-203` layers and repository-file restrictions — restrictions in `security.md`
  spec (`configuration.md:193-200`); order is code (`crates/server/src/settings/layers.rs`).
- `configuration.md:208-221` saved policy record details — code states it (`settings/tests.rs
  saved_policy_marks_original_project_text_even_under_a_local_override`); product carried in section 9.
- `configuration.md:375-382` path limits 1,024/4,096 — code states it
  (`settings_injected_paths_are_rejected_independently`); agents meet it, see `agents.md`.
- `configuration.md:383-395` repository guidance never enters instructions — in `security.md` spec.
- `configuration.md:408-412` what is not configurable — `AGENTS.md` (mechanism and behaviour) and D19.
- `zero-setup.md:1-23` the rule and its consequences — in `requirements.md` spec and `AGENTS.md`.
- `zero-setup.md:178-190` open-file limit of at least 80 — internal budget; code states it
  (`crates/rvw/src/daemon.rs`, `daemon_reports_an_unusable_file_limit`), and the error names it.
- `zero-setup.md:191-198` 64 KiB public header buffer — internal; code states it; security reason
  belongs to `security.md` if wanted.
- `zero-setup.md:245-263` setup inventory — carried in section 1 ("Nothing to set up"); `277-284`
  assistant off until connected — `planned.md` spec; `311-319` — `requirements.md` spec.
- `measurements.md:851-853` C# offers a list where inheritance could change the overload — a C#
  row in the parser-support-rows spec.
- `crates/server/src/settings/registry.rs:298-310` `viewer.fold_unchanged` and
  `viewer.split.sync_scroll` are declared but nothing reads them — not written as features (folding
  is a `roadmap.md` line).
- `offline-reference.md:60-66`, `79-82`, `132-141`, `155-162`, `220-225`, `236-245`, `266-274`,
  `283-285` Rust binding rows; `offline-reference.md:304-311` Python — language rows: go to the
  #275 Rust and Python pages or are dropped; not this page.
- `offline-reference.md:190-199` Rust card budgets — internal budget; code states it
  (`crates/server/src/navigation/rust_sources.rs`).
- `offline-reference.md:200-205` ordinary navigation stays when card checks give up — a test
  states it; the Rust specifics are a row in the parser-support-rows spec.
- `viewer-api.md:7-16`, `116-128`, `242-255` path keys, symlinks, text nodes, inert Markdown — in
  `security.md` spec (`viewer-api.md:12-15`, `127`, `244-254`).
- `viewer-api.md:153-168` docs index and text-node contract — in `agents.md`/`requirements.md` specs;
  client contract otherwise stated by `client/src/viewer/links.ts`.
- `viewer-api.md:42-63` search limits — carried in section 10; request shape is code
  (`crates/server/src/viewer/search.rs`).
- `viewer-api.md:256-265` Markdown code-block highlighting 64 KiB / 500 ms and parser 1 MiB /
  32,768 events — the 1 MiB fallback is carried in section 10; the rest is code
  (`crates/server/src/viewer/markdown.rs:41-66`).

Handoffs: merged into the target specs.
