# Spec: docs/planned.md

**Purpose.** For each piece of unbuilt work that is decided: what was decided and what it must satisfy,
with the reason where it matters. No mechanism beyond what a decision fixes. Where an open issue states
the plan, the page links the issue and adds only what the issue does not say. Decision records (D3, D10,
D11, D14, D16, D27, D28, D31) stay on the decision pages; this page links them and does not restate their
options or reasons.

**Projected lines:** about 135 (63 items, most about 2 lines with blanks and the link items one, 7 headings, intro). 63 items. Sources at b7d8fa01. Code checks in brackets.

## Sections and items

### Intro (4 lines)
- One line: nothing on this page is built; when part of it is built, its text leaves this page (code and
  `using.md` take over) and any requirement moves to `requirements.md`. — product — (new framing per AGENTS.md)
- Link the roadmap for order and open questions. — product — roadmap.md:32-33

Spec note (not page text): only what is decided is listed; proposed keys and proposals go nowhere. Item ids
are not renumbered: a gap is a cut item.

### The built-in assistant (about 80 lines)
Status line: required (D16); connects in the two ways of D10; boxes and panel per D27 and D28. [Unbuilt: no
provider, loop or chat code; `assistant.*` keys are declared in crates/server/src/settings/registry.rs and
read by nothing.]

What it is
- P-AST-1 A chat inside Review Master for quick questions without leaving the window; it uses the same viewer
  tools as any agent and has no tool the others lack, apart from drafting a comment. — decision —
  assistant.md:15-21; decisions.md:610-613, 688-692
- P-AST-2 Reason the design rests on: the index finds, the model judges (`find_references` answers "where is
  this used", the model picks what matters and says why), so answers are fast, cheap and as current as the
  viewer. — reason — assistant.md:201-204
- P-AST-3 It works on a repository nobody prepared: no index to build first, no project to configure; it can
  search and read while the background index fills. — requirement — assistant.md:253-256
- P-AST-4 Each message carries the view context: review, open file, visible range, selection and the target
  (token, line, enclosing function or type). — requirement — assistant.md:260-263; ui.md:796-797, 833-834
- P-AST-5 Answers act on the view (open, highlight, location list, tour) the moment the call arrives, before
  the text finishes; every reference to code is a checked location link. — requirement — assistant.md:229-233,
  132-133; ui.md:843-847

Its tools
- P-AST-6 Read tools: list files, list changes, read lines, outline, diff, search, definition, references,
  related files, threads. They never change anything. On for the built-in assistant (its only way to read);
  off by default for outside agents and turned on by a setting, because outside agents pay in context for
  each tool and usually have their own checkout. When built, list them in `agents.md`'s MCP/CLI table. —
  decision — assistant.md:74-79, 181-195 [none exist: no `list_files`, `find_references` in crates]
- P-AST-7 Read tools return handles; `show` and `annotate` accept them; a handle names one state of the
  snapshot and is carried forward by its text when a working tree changes. A location with neither handle nor
  quote is unverified. (The quote check itself is built; see `agents.md`.) — requirement — assistant.md:140-144,
  152-154
- P-AST-8 `draft_comment`, for the built-in assistant only: puts a draft in a comment box at a location, marked
  as drafted by the assistant; you post or discard it. — decision — assistant.md:197-199; ui.md:848;
  decisions.md:881-882

What it may and may not do (requirements, with the reason)
- P-AST-9 Read-only towards code, the repository and the disk, except Review Master settings when asked, through
  the same two settings tools outside agents use, each change shown with an undo. — requirement — assistant.md:345-348;
  configuration.md:136-138
- P-AST-10 It does not decide: never checks off, resolves a thread or responds; it can draft a comment. —
  requirement — assistant.md:349-350
- P-AST-11 It moves the view only when asked; every jump goes into the jump history. — requirement —
  assistant.md:351-353; ui.md:800-803
- P-AST-12 No network tools: nothing leaves except the model calls. — requirement — assistant.md:354-355
- P-AST-13 Reason for 9-12: code under review and agents' notes are untrusted and may carry instructions; with
  these limits a hostile file can cause only a misleading answer (defence: every claim has locations), a
  misleading comment draft (defence: the mark stays on the posted comment and the agent is told a model drafted
  it), or a changed setting (defence: notice and undo; the few settings that run repository code or send code
  or audio somewhere new are the open point in D12). This page holds these security rules; `security.md` links
  here. [built part: crates/core/src/model.rs Author `assistant_drafted`] — reason — assistant.md:357-371; decisions.md:474-487; review-model.md:609-611; overview.md:359-368
- P-AST-14 Answers use restricted Markdown: no HTML, no images, links only to locations. — requirement —
  assistant.md:373-374

Asking in place and the chat panel (D27, D28, D25 decide these; link them, state only what they leave out)
- P-AST-15 An empty question asks for an explanation of the target. — decision — ui.md:803-804
- P-AST-16 A question is private: not a thread, not stored in the review, no events, not delivered to the
  submitting agent, leaves the queue unchanged; one action turns an exchange into a comment draft that keeps
  the assistant's mark. — requirement — assistant.md:282-288; ui.md:806-808, 819-824; review-model.md:620-623
- P-AST-17 Each question keeps its own box; a closed box leaves a marker by the line and a mark in the strip; if
  you moved on when the answer arrives, a notice offers to take you back and the view does not move by itself.
  — decision — ui.md:809-813; decisions.md:1184-1187
- P-AST-18 One line: boxes, the chat (`a`) and asking about the target in the chat are one conversation: link
  D27. — reference — decisions.md:1176-1191
- P-AST-20 One line: model, effort and selectors are picked in the panel, a question box has no controls: link
  D28. — reference — decisions.md:1201-1219

Selectors
- P-AST-21 A selector is a named, person-defined drop-down of options, each carrying prompt text sent with every
  question; free-form (Review Master gives it no meaning); none by default; any number, prompts sent together;
  an option's prompt may be empty. Keep the owner's two-option example (`assistant.selectors.explanation`,
  Simple/Detailed) as the one example. — decision — assistant.md:303-331; decisions.md:1205-1206
- P-AST-22 The choice sticks until changed and applies from the next question; each option is a palette
  command and can take a key. — decision — assistant.md:333-336

Connecting it
- P-AST-24 One line: off until you set up a connection, nothing picked for you: link D12. — reference —
  decisions.md:351-354, 462-467
- P-AST-25 The panel lists the ways to connect available on this machine and you pick one; a key's value is
  read only once its way is picked, and nowhere else is searched for keys. — requirement — assistant.md:378-390;
  zero-setup.md:285-288
- P-AST-26 Code leaves the machine only when you use the assistant, only to the connection in use, which the
  panel names; it can be turned off globally or per repository; with no connection everything else works. A key
  stays in the daemon and never reaches the web client (the write-only key rule is `security.md` item 28; link it). —
  requirement — assistant.md:415-419; overview.md:366-367
- P-AST-27 One line: the two runtimes: link D10. — reference — decisions.md:341-349
- P-AST-28 What Review Master tells a wrapped client is short (the request, where you are, what the tools are
  for), per D17. — requirement — assistant.md:433-435
- P-AST-29 Lock-down, required for each client and version before it is offered: built-in tools off (edits,
  shell, web, browser, computer control); none of the user's configuration loaded (MCP servers, hooks, skills,
  instruction files); started in an empty directory; provider keys removed from its environment (reason: a
  client that finds a key may bill it instead of the subscription that was picked); no session file except where
  Review Master puts it; a credential made for that one session that opens only the assistant's tools. A client
  that cannot meet every point is not offered. D10 links this list; it is the one copy. — requirement —
  assistant.md:447-459; zero-setup.md:298-301; decisions.md:368-371; overview.md:346-348
- P-AST-30 Before each agent's option ships: test the client (which tools it really has, what it loaded, how it
  signed in, what it wrote to disk); read its terms again (not offered if they say no); measure added time to
  first action and tokens per request. That an option exists does not show isolation. — requirement —
  assistant.md:459-464; decisions.md:359-372; roadmap.md:133-137
- P-AST-31 The wrapped client is slower to start, uses the subscription's shared limits and gives less control;
  it is offered because many people would sooner use a subscription they pay for than set up a key. — reason —
  assistant.md:442-446, 466-467

How it is judged
- P-AST-32 A set of test questions with known answers on a real review measures location correctness and time
  to the first visible action, per model. — requirement — roadmap.md:259-260
- P-AST-33 Done when the owner can ask where something is handled, typed or spoken, get checked locations and
  click through faster than searching by hand; and when on an unseen repository a tour and a few questions give
  a working picture faster than reading it in an editor. — requirement — roadmap.md:264-267
- P-AST-34 Budget: tool call to list on screen in 100 ms — link `budgets.md`, do not restate. The provider's
  time before the tool call is outside it and is measured per model once the assistant is built. — budget —
  overview.md:271; measurements.md:742

### Voice (about 30 lines)
Status line: dictation is planned; reading answers aloud is an open question (roadmap); provider defaults are
D11 (proposed). [Unbuilt: no voice code in client or crates.]
- P-VOI-1 Why: review writing is short, and speaking keeps eyes on the code; works with no setup. — reason —
  voice.md:3-5
- P-VOI-2 Where: every place you can type — comment box, question box, chat, review notes and response notes;
  with the pointer on code and no field open, holding the key opens a question box there and releasing sends it.
  — decision — voice.md:12-20; ui.md:852-856; decisions.md:579
- P-VOI-3 Hold to talk or tap to toggle, one key, told apart by how long it is held. — decision — voice.md:26-28
- P-VOI-4 Partial text streams into the field; silence is trimmed. — requirement — voice.md:29-30
- P-VOI-5 Nothing is posted by voice alone: dictation fills a field; release sends only a question to the
  assistant (box or chat); a comment is never posted by releasing a key; text is sent only after the final
  transcription arrives. — requirement — voice.md:39-41, 102-103
- P-VOI-6 Vocabulary: names on screen (file symbols, selection, current item) go to the recogniser or clean-up
  as hints, so "session store load" can become `SessionStore::load`; the main thing a review tool adds. —
  requirement — voice.md:35-38
- P-VOI-7 Clean-up pass: local rules by default (nothing leaves the machine); a model-based pass that can take
  your instructions is off until turned on, because it sends the text to the assistant's provider. — requirement
  — voice.md:31-34
- P-VOI-8 Default provider: the best one on the machine that keeps audio local (the OS's where good, else a
  local model downloaded once on first use with progress); a cloud provider only when selected by you or an agent
  you asked. Options and per-platform choice: D11, settled by measurement. — decision — voice.md:56-59;
  decisions.md:410-417
- P-VOI-10 Provider keys and models stay in the daemon; the UI captures the microphone and streams to it, so it
  works the same in a browser tab and the desktop shell. Microphone capture needs a secure origin: loopback
  counts; another machine needs HTTPS. — requirement — voice.md:87-90
- P-VOI-11 Privacy: records only while the key is held or toggle on, and shows it; audio is never stored, only
  the text where you put it; with a local provider audio never leaves; with hosted providers, screen names go to
  the speech provider and a dictated question to the assistant's provider, as a typed one does. Write it as
  behaviour, not a list of promises. — requirement — voice.md:92-103; voice.md:56-58
- P-VOI-12 Budget: first partial text within 500 ms with a local provider — link `budgets.md`. — budget —
  overview.md:275

### Precise navigation (about 45 lines)
Status line: tier 0 (parser) is built; everything here refines it. D3 (proposed) holds the reasons. [Unbuilt: no
SCIP, LSIF, tags or language-server code in crates.] The security requirements for found indexes and for anything
that runs repository code are `security.md` items 17 and 18: link them and state only the behaviour here.
- P-NAV-1 A supplied SCIP index: attach and remove it through the CLI and MCP (per #260; owner to confirm); the
  plan is issue #260 (link, do not restate). — unbuilt — code-intelligence.md:936-961; roadmap.md:271;
  decisions.md:151-154 (issue #260 supersedes the "a CLI command, not an MCP tool" sentence at
  code-intelligence.md:957-959)
- P-NAV-2 An index is only believed after a check against the blobs of the commit it claims: an index from a
  different or dirty tree is refused; a file whose places do not hold the names the index says falls back to tier
  0; an index covers one commit, so the other side of a comparison uses tier 0 unless a second index is attached.
  — requirement — code-intelligence.md:950-955 (not in #260)
- P-NAV-3 An index already in the repository (SCIP or LSIF in the usual place) is used without being asked;
  it is repository content, checked at both ends of every answer; a mismatch falls back to tier 0; its answers
  are labelled as from an index in the repository, distinct from an attached one. — requirement —
  code-intelligence.md:967-974; decisions.md:151-152
- P-NAV-4 A found index has no commit, and an alias change elsewhere can alter an answer while both files stay
  the same; so it drives a jump only where tier 0 does not reach a different answer through an import, else both
  are listed. — requirement — code-intelligence.md:976-982
- P-NAV-5 A `tags` file adds name matches only, so its answers are lists. — requirement — code-intelligence.md:984-985
- P-NAV-6 Building an index with a tool already on the machine is an offer, one click, shown beside a best-match
  result, for a working tree the tool can read in place; then built in the background and kept current. Not
  automatic because it can take minutes and gigabytes (opening must stay instant) and may run project code; a
  setting makes it automatic. — decision — code-intelligence.md:992-1004; decisions.md:152-154
- P-NAV-7 Before building the found/offered tiers: survey which toolchains leave a usable index or build state
  and measure each indexer on a built project. — requirement — code-intelligence.md:1009-1010; roadmap.md:87-88
- P-NAV-8 A live language server, if still wanted: off until turned on for a repository (a setting a person or
  agent can change), because it may run build scripts and macros from the change under review; it gives nothing
  for the base side. — decision — code-intelligence.md:1012-1025; roadmap.md:272-273; overview.md:350-351
- P-NAV-9 Precise answers feed the same per-file answers as tier 0 and are marked precise; the UI does not push
  the optional tiers beyond that small offer. — requirement — code-intelligence.md:339, 385-386, 1147-1149
- P-NAV-10 Go to implementation: from declarations to implementing types, methods and
  subclasses; structural interfaces (Go, TypeScript) need separate evidence. — unbuilt —
  code-intelligence.md:932-934; ui.md:608
- P-NAV-11 Language levels: Highlight (grammar and highlight query), Navigate (definitions by scope and name,
  references, implementation, outline; outlines and go to implementation are unbuilt at every level), First
  class (import resolution and the measured bar). Goals: first class
  Rust, TS/JS (JSX), Python, Go, C/C++, Java, C#, PHP; navigate Kotlin, Swift, Ruby, Zig, Lua (owner keeps these);
  highlight JSON, TOML, YAML, HTML, CSS, SQL (no grammar yet), shell and other config and markup; Markdown rendered. No language
  meets the first-class bar yet (link `budgets.md`). This page holds the goals and level definitions. —
  requirement — code-intelligence.md:1042-1062
- P-NAV-12 One line: the first-class bar and its counting rules are on `budgets.md`; link
  `budgets.md#navigation-accuracy-bar-proposed`, do not restate. — reference — code-intelligence.md:1123-1132
- P-NAV-13 A language that misses the bar is not listed as first class, stays on tier 0 and is labelled best
  matches more often. — requirement — code-intelligence.md:1134-1149
- P-NAV-14 The larger study on fresh code, including library identifiers where the right answer is "defined
  outside": issue #55 (link). — unbuilt — code-intelligence.md:1113-1121; decisions.md:162-165

### Reading and commenting (about 12 lines)
- P-RD-1 Symbols list (owner, D15): every function, type and method in the open file, nested, in file order;
  hidden until asked, then stays in the right panel across files; selecting scrolls; typing
  narrows; the symbol containing the target is marked; with a comparison, touched symbols are marked and one
  toggle shows only those. [no client code] — decision — ui.md:637-647; decisions.md:570
- P-RD-2 Rendered Markdown is not a dead end: pointing, `c` and `q` act on the block under the pointer; a comment
  on a rendered paragraph is anchored to its file lines so the agent receives it like any other; with a comparison,
  changed blocks carry a margin bar. — unbuilt — ui.md:443-446; roadmap.md:32, 210; code-intelligence.md:294-297
- P-RD-3 In rendered Markdown, a relative link opens the file in the viewer at the same snapshot, images in the
  repository are shown from the snapshot, and a few harmless README tags are kept. [not built: links and images
  are inert text today] — unbuilt — code-intelligence.md:301-306; code-intelligence.md:319-321

### Reviewing a pull request (about 4 lines)
- P-PR-1 Wanted by the owner (D31): a pull request can be opened as a review, its description as the summary;
  read through the host's signed-in CLI (`gh` first), no token lookup; nothing written back until decided. The plan,
  open points and done-when (including `rvw pr`) are in issue #20 — link it, do not restate. — decision —
  decisions.md:1289-1323; decisions.md:1301-1309;
  overview.md:311-313; roadmap.md:295, 303

### Changing code from inside (D14, under consideration; about 4 lines)
- P-CHG-1 Not a requirement; review and exploration come first; recorded so the design does not rule it out. —
  decision — assistant.md:471-473; decisions.md:520-521; overview.md:307-316
- P-CHG-2 One line: the shape if taken and what would decide it: link D14. — reference — decisions.md:520-546

## Considered and left out (requirement/decision rows and limits in roadmap, voice, assistant, extensibility,
offline-reference not carried, plus planned items dropped)

assistant.md, ui.md and voice.md: proposed, or held by a decision (P-AST ids are the cut or reduced items)
- assistant.md:270-272, ui.md:795-805 — `q` box, `Enter`/`Shift-Enter` (was P-AST-15): `q` and the box are D27;
  the line keys are not decided anywhere.
- assistant.md:290-291, ui.md:814-815, 828-834 — boxes and chat as one conversation, `a`, `Shift-q` (were P-AST-18,
  P-AST-19): D27; `Shift-q` proposed.
- assistant.md:409-413 — model, effort, selectors in the panel (was P-AST-20): D28.
- assistant.md:334-339 — re-ask under a new choice, `get_context` exposing selectors (was P-AST-23): proposed.
- assistant.md:378-379, 388; zero-setup.md:277-283 — off until connected (was P-AST-24): D12.
- assistant.md:381-390; zero-setup.md:270-275 — the four choices and the three checks behind them (P-AST-25,
  reduced to its rule): mechanism of an unbuilt feature, as the D12 spec leaves out (decisions.md:355-357).
- assistant.md:423-438 — the two runtimes (was P-AST-27): D10.
- assistant.md:110-111, 58-59 — tours leaving annotations, a setting turning moves into a notice (were P-AST-35,
  P-AST-36): proposed.
- ui.md:946, ui.md:915, ui.md:931 — proposed keys `Ctrl-Space`, `Shift-g`, `o`.
- voice.md:61-63 — voice settings list (was P-VOI-9): speculative until voice is built and declared.
- assistant.md:479-534 — worker role, result as a diff, points to settle, what is kept possible (were P-CHG-2 to
  P-CHG-6): D14 is under consideration and holds the shape; the rest is undecided.

voice.md
- voice.md:43-55 — provider table: duplicate of D11's option table (decisions.md:403-408); decisions page owns it.
- voice.md:65-86 — sequence diagram: mechanism (owner: drop speculative mechanism); P-VOI-10 keeps the constraint.
- voice.md:21-23 — example prose; P-VOI-2 covers it.

assistant.md
- assistant.md:23-25 — `q` routing to the submitting agent: superseded by D27 (decisions.md:1193-1195).
- assistant.md:42-73, 81-109, 113-134, 145-151, 173-180 — built viewer tools, annotations, locations, the quote
  check (crates/server/src/viewer/actions/locations.rs `locate`, windows.rs; client/src/agents.tsx); owned by
  `using.md`/`agents.md`.
- assistant.md:27-41, 235-251 — example table and exploring prose: product marketing; tours and lists are built
  for outside agents (using.md), chat part is P-AST-1/5.
- assistant.md:156-172, 206-228 — diagrams of the loop: mechanism.
- assistant.md:297-302 — selector motivation: P-AST-21 keeps the decision.
- assistant.md:311-325 — TOML example: kept as one example in P-AST-21; key names are in registry.rs.
- assistant.md:392-408 — assistant settings TOML: names declared in crates/server/src/settings/registry.rs.
- assistant.md:415 — key never sent to the web client: duplicate of configuration's write-only key rule
  (configuration.md:158-164).
- assistant.md:421-427 — loop details beyond P-AST-27: mechanism.
- assistant.md:496-516 — change-request sequence diagram and "start an agent on this" for unlistened reviews:
  speculative mechanism.
- assistant.md:538-545 — open points: moved to roadmap open questions (terms, history, prompt vs tools).

roadmap.md
- See roadmap spec's list. M5 bullets roadmap.md:250-262 carried as P-AST-15-18, 20-22, 24-25, 27, 32, P-VOI-*.
- roadmap.md:274-276 — moved blocks, suggested changes, signed installers, callbacks: one-line roadmap "Next"
  items, not decided enough for this page.

extensibility.md
- extensibility.md:1-7 — history (D34; Git has the earlier proposal).
- extensibility.md:8-35 — the store/code boundary as built: crates/core/src/kind.rs `Kind`, crates/git; AGENTS.md
  layout section names the crates.
- extensibility.md:36-42 — "keep the boundary where it serves code workflows": already stated in AGENTS.md
  "The design" (keep the boundary between the review store and Git) and D34.

offline-reference.md (all built; nothing planned)
- offline-reference.md:1-50, 74-78, 183-189, 286-290, 312-319 — built behaviour; client/src/reference/catalog.txt,
  index.ts, client/tests/reference.test.js, crates/intelligence/tests/navigation.rs.
- offline-reference.md:200-205 — requirement "ordinary navigation stays available when card checks give up":
  stated by tests crates/server/src/navigation.rs `rust_string_methods_keep_navigation_when_an_extra_source_exceeds_the_budget`;
  the Rust part is a row in the parser-support-rows spec.
- offline-reference.md:190-199 — limits: Rust page rows (reader-visible) per the brief; not this page.
- offline-reference.md:320-341 — maintenance procedure: belongs beside the catalog (a comment in
  scripts/python-reference.py or the catalog), not in docs.

code-intelligence.md (unbuilt tiers only)
- code-intelligence.md:211-215 — planned pipeline (changed files ready when `submit_review` returns, nearest
  first): mechanism; the budgets (overview.md:270-273) are the requirement.
- code-intelligence.md:987-991 — dated survey of toolchains: history; P-NAV-7 keeps the task.
- code-intelligence.md:1006-1008 — storage of found indexes: mechanism.
- code-intelligence.md:1017-1020 — how the language server is started: speculative mechanism.
- code-intelligence.md:1026-1032 — prior art (stack graphs): history.
- code-intelligence.md:1060-1070 — C#/PHP current coverage: language pages (#275); PSR-4 is a PHP row in the parser-support-rows spec and a `roadmap.md` "Next" line.

zero-setup.md / mcp-api.md (read for unbuilt items)
- zero-setup.md:290-296, mcp-api.md:1222 — `rvw assistant connect --from-env`: speculative, depends on the
  unbuilt service manager.
- mcp-api.md:1225 — `rvw index attach <commit> <file>` syntax: issue #260 owns the interface.
- zero-setup.md:249, 251, 259 — `.gitattributes` language overrides, restriction to listed directories, following
  the system theme: proposals, not decided [no code].
- mcp-api.md:1246-1249 — `rvw code <operation>`: the read tools' command form follows P-AST-6 when they are built;
  not decided.
- ui.md:374-375, 383, 918 — whitespace and fold toggles (`f`): wanted, design not settled; `roadmap.md` "Next"
  group B lines.
- review-model.md:430-431 — removing history entries and an age setting: undecided; the `roadmap.md` retention
  question.
- decisions.md:243 — D6's callback URL for orchestrators: not decided beyond a wish; `roadmap.md` "Next" carries it.
- mcp-api.md:75-80, 1006-1012, 1027, 1035-1036 — session-start hooks, Streamable HTTP, per-client wait tuning, the
  MCP tasks extension: speculative, no decision names them; the tasks extension is a D6 alternative.

Handoffs: merged into the target specs.
