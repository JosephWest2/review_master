# Spec: docs/decisions/reading.md

Purpose: how code is read and navigated in the viewer. Projected lines: ~105 (7 entries × ~14 + 4).

## D3: Navigation without a language server
- Decision: navigation in tiers: a parser tier that is always on, an optional precise index, an optional live language server; when the parser is unsure it shows a ranked list rather than jumping. Type: decision. Source: decisions.md:146-149.
- Status: Proposed; parser tier built (crates/intelligence); index and language-server tiers not built (planned.md).
- Why not only a language server: needs a checkout and usually a build, warms up slowly, covers one snapshot, may run code from the change under review. Why not only the parser: no types, so some lookups are ambiguous, and a tool that silently jumps wrong would not be trusted. Type: reason. Source: decisions.md:156-160.
- A found index's answer is used for a jump only where the parser does not disagree, because an index in the repository is not trusted. Type: requirement (unbuilt). Source: decisions.md:1032.
- What would change it: a larger comparison against a language server on real diffs could justify recommending an attached index for a language that misses the bar; the current sample is too small for a first-class claim. Source: decisions.md:162-165.
- Alternatives: language server only; parser only (both above). Source: decisions.md:156-160.

## D15: Pointing, not a cursor
- Decision: the mouse pointer names the target; there is no text cursor; a selection overrides it; single keys act on it; no Vim mode. Type: decision. Source: decisions.md:555-557, 571.
- Status: From the owner 2026-12-11; built except the symbols list (planned.md).
- Why: a cursor exists so text can be typed at it; nothing is typed into the code, so it is only a second pointer to move to where the eyes already are. Type: reason. Source: decisions.md:559-561.
- Keyboard use: after a jump sets the target, the arrow keys move it, a limited cursor added for use without a mouse; the owner holds that a cursor is meaningless here, so it is the first thing to cut if not wanted. Type: decision. Source: decisions.md:580-583.
- What would change it: none stated; write "nothing foreseen".
- Alternatives: a text cursor (above); an optional Vim mode (added, held, then dropped with the cursor). Touch screens are out of scope (desktop tool). Source: decisions.md:597, 604-606.

## D24: Solid code, a plain header and a curated reading list
- Decision: nothing is inserted between lines of code (threads, drafts, questions, annotations are markers beside lines, opening over the code); a plain header (title, *Blocking* only when blocking, the options; no counters, no agent-listening sign); the explorer shows every file; the reading list is curated, never filled from the diff automatically. Type: decision. Source: decisions.md:1065, 1069-1071.
- Status: From the owner 2026-12-11, from mockup feedback; built; its two open placements were settled by D26 (note) and D25 (launcher). Source: decisions.md:1055-1060.
- Why: no unlisted items or counters, so the reader sees the agent's chosen path and the explorer shows the rest. Type: reason. Source: decisions.md:1071, 1075-1076.
- What would change it: none stated; write "nothing foreseen".
- Alternative: the daemon adding an *unlisted* item for every uncovered change, counted in the header (the earlier design, replaced). Source: decisions.md:1075-1077.

## D26: A right panel that can be put away
- Decision: a right panel and a left panel, each can be put away; the right panel holds the assistant chat; the note for the open item is one line above the code that expands; the review summary opens from a *Summary* button beside the options as a box at the top right. The lists of threads and annotations do not return. Type: decision. Source: decisions.md:1135-1142, 1144-1157.
- Status: From the owner 2026-12-11; note bar and summary built, assistant panel not built.
- Why: the chat is also how a reading list gets written when there is none; a summary card over the code covered the code. Type: reason. Source: decisions.md:1137-1138, 1155.
- What would change it: none stated.
- Alternatives: no right panel (rounds 2 and 3); a summary card over the code (C3 first drew it). Source: decisions.md:1130-1131, 1155.

## D29: A compact comparison control that agents can set
- Decision: two pickers side by side, "at" vs "compared with", each chosen separately; *None* in a different colour when nothing is compared; each shows only a name; the menu is a title, a search field, *None*, then branch names. An agent can set both. Type: decision. Source: decisions.md:1227, 1232-1240.
- Status: From the owner 2026-12-11; built (client/src/Selectors.tsx; `show` takes `at` and `compare`).
- Why: the spelled-out header took too much room; *None* in a branch colour could be read as a branch called None. Type: reason. Source: decisions.md:1228-1230, 1234-1235.
- What would change it: none stated.
- Alternatives: a single merged control (`main -> sessions-to-db`), rejected: the two must be separate; icons (likely to confuse); a menu of comparison kinds with descriptions (overdone). Source: decisions.md:1230, 1237-1239, 1248-1249.

## D30: File filters in the explorer
- Decision: a filter panel replaces the all/changed switch: Include and Exclude match paths, Contains and Lacks filter by file text, Changed only narrows a comparison; no "all" option, everything shows until a filter is on. An agent can set the filters. Type: decision. Source: decisions.md:1261-1267.
- Status: From the owner 2026-12-11; built (client/src/Explorer.tsx); details not confirmed by the owner (roadmap open question).
- General rule: whatever the owner can set about what the window shows, an agent can set too. Type: requirement. Source: decisions.md:1285-1286.
- What would change it: none stated.
- Alternative: the all-files / changed-files switch (replaced). Source: decisions.md:1261-1262.

## D35: Documentation beside the code
- Decision: show a resolved name's signature, provenance and a short excerpt from the declaration as soon as it is underlined, in the free space beside the code aligned with the line, or a compact card above when space is tight; the source stays still. Type: decision. Source: decisions.md:1401-1404.
- Status: Accepted 2026-12-12; built (client/src/viewer/hover.ts).
- Why: reading often means checking several names in a row; the reader keeps their place; the parser already sees the declaration in the snapshot, so the text arrives with the links, with no language server and no request on pointer movement. Type: reason. Source: decisions.md:1415-1419.
- What would change it: none stated.
- Alternatives: none recorded.

## Considered and left out
- decisions.md:142-145 question: folded.
- decisions.md:151-154 index used automatically, build offered in one click: unbuilt mechanism; handed to planned.md.
- decisions.md:565-570 owner's key list (`c`, `q`, search): product, code (client/src/commands.ts) and using.md; `q`'s "full tool set" predates D27.
- decisions.md:573-579, 584-588 keys added in writing (`g`, `w`, `v`, `b`, `p`, blurb keys): product, code; `Shift-g` implementation and `f` fold were proposed and are not built: dropped.
- decisions.md:589-599 costs table: implemented rows are code; plain click and screen-reader mode are roadmap.md:287-288 rows already.
- decisions.md:600-606 what D15 changed elsewhere: history; Vim kept as one alternative.
- decisions.md:1061-1073 D24 rows: reader surfaces, marks strip, opening a range (one-third rule, client/src/viewer/render.ts), explorer marks, exploring lists: product and code; right-panel row superseded by D26.
- decisions.md:1079-1086 D24 still open: note placement settled by D26, navigation by D25; the two remaining (pointing out unlisted changed files; peek between lines) are speculative and dropped.
- decisions.md:1158-1162 summary open-on-first-view, `i`, Escape: open question already in roadmap.md (summary box row); keys are code.
- decisions.md:1164-1167 what D26 needs from the model: history (add_items delivered).
- decisions.md:1242-1246, 1251-1253 D29 defaults and agent parameters: product and code (client/src/Selectors.tsx; `show`); roadmap.md pickers row keeps the open question.
- decisions.md:1269-1283, 1284-1287 D30 form and details: product and code (client/src/Explorer.tsx); roadmap.md file-filters row keeps the open question; the extension to other view choices is speculative.
- decisions.md:1406-1413 D35 presentation: product and code (client/src/viewer/hover.ts); the HTML-as-text rule goes to security.md.
- code-intelligence.md:957-959 attaching an index is CLI-only because it would sit in every agent's tool list: belongs with the unbuilt index tier, handed to planned.md.

## Handoffs
- planned.md: precise index tier: an index file already in the project is used without a command; where a language tool and a built project exist, building one is offered in one click because it can be slow and run the project's code; attaching is a CLI command, not an MCP tool, because it is rare and would cost every agent context. Type: unbuilt. Source: decisions.md:151-154; code-intelligence.md:957-959.
- planned.md: the symbols list for the file, hidden by default (owner-specified in D15, not built). Type: unbuilt. Source: decisions.md:570.
- security.md: documentation cards use only text that arrived with the links or ships with the reader, and treat HTML and link destinations as text. Type: requirement. Source: decisions.md:1412-1413.
