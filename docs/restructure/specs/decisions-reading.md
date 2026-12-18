# Spec: docs/decisions/reading.md

Purpose: how code is read and navigated in the viewer. Each entry has only the five fields: Decision / Status / Why / What would change it / Alternatives. Projected lines: ~109 (7 entries × ~15 with blanks + 4).

## D3: Navigation without a language server
- Decision: navigation in tiers: a parser tier that is always on, an optional precise index, an optional live language server; when the parser is unsure it shows a ranked list rather than jumping. Type: decision. Source: decisions.md:146-149.
- Status: Proposed; parser tier built; index and language-server tiers not built (link `planned.md`).
- Why: a language server alone needs a checkout and usually a build, warms up slowly, covers one snapshot, and may run code from the change under review; the parser alone has no types, so some lookups are ambiguous, and a tool that silently jumps wrong would not be trusted. Type: reason. Source: decisions.md:156-160.
- What would change it: a larger comparison against a language server on real diffs could justify recommending an attached index for a language that misses the bar (link `budgets.md#navigation-accuracy-bar-proposed`). Source: decisions.md:162-165.
- Alternatives: language server only; parser only (both above). Source: decisions.md:156-160.

## D15: Pointing, not a cursor
- Decision: the mouse pointer names the target; there is no text cursor; a selection overrides it; single keys act on it; after a jump the arrow keys move the target, for use without a mouse. Type: decision. Source: decisions.md:555-557, 571, 580-583.
- Status: From the owner 2026-12-11; built except the symbols list (planned.md).
- Why: a cursor exists so text can be typed at it; nothing is typed into the code, so it is only a second pointer to move to where the eyes already are. Type: reason. Source: decisions.md:559-561.
- What would change it: the arrow-key target is the first thing to cut if not wanted. Source: decisions.md:580-583.
- Alternatives: a text cursor (above); an optional Vim mode (no cursor to drive). Source: decisions.md:597, 604-606.

## D24: Solid code, a plain header and a curated reading list
- Decision: nothing is inserted between lines of code (threads, drafts, questions, annotations are markers beside lines, opening over the code); a plain header (title, *Blocking* only when blocking, the options; no counters, no agent-listening sign); the explorer shows every file; the reading list is curated, never filled from the diff automatically. Type: decision. Source: decisions.md:1065, 1069-1071.
- Status: From the owner 2026-12-11; built. Source: decisions.md:1055.
- Why: no unlisted items or counters, so the reader sees the agent's chosen path and the explorer shows the rest. Type: reason. Source: decisions.md:1071, 1075-1076.
- What would change it: nothing foreseen.
- Alternative: the daemon adding an *unlisted* item for every uncovered change, counted in the header: the reader no longer sees the agent's chosen path. Source: decisions.md:1075-1077.

## D26: A right panel that can be put away
- Decision: a right panel and a left panel, each can be put away; the right panel holds the assistant chat; the note for the open item is one line above the code that expands; the review summary opens from a *Summary* button beside the options as a box at the top right. Type: decision. Source: decisions.md:1135-1142, 1144-1157.
- Status: From the owner 2026-12-11; note bar and summary built, assistant panel not built.
- Why: the chat is also how a reading list gets written when there is none; a summary card over the code covered the code. Type: reason. Source: decisions.md:1137-1138, 1155.
- What would change it: none stated.
- Alternatives: no right panel (no place for the chat); a summary card over the code (covered the code); lists of threads and annotations in a panel (not brought back). Source: decisions.md:1130-1131, 1142, 1155.

## D29: A compact comparison control that agents can set
- Decision: two pickers side by side, "at" vs "compared with", each chosen separately; *None* in a different colour when nothing is compared; each shows only a name; the menu is a title, a search field, *None*, then branch names. An agent can set both. Type: decision. Source: decisions.md:1227, 1232-1240.
- Status: From the owner 2026-12-11; built.
- Why: the spelled-out header took too much room; *None* in a branch colour could be read as a branch called None. Type: reason. Source: decisions.md:1228-1230, 1234-1235.
- What would change it: none stated.
- Alternatives: a single merged control (`main -> sessions-to-db`): the two must be separate; icons (likely to confuse); a menu of comparison kinds with descriptions (overdone). Source: decisions.md:1230, 1237-1239, 1248-1249.

## D30: File filters in the explorer
- Decision: a filter panel: Include and Exclude match paths, Contains and Lacks filter by file text, Changed only narrows a comparison; no "all" option, everything shows until a filter is on. An agent can set the filters. Type: decision. Source: decisions.md:1261-1267.
- Status: From the owner 2026-12-11; built; details not confirmed by the owner (roadmap open question).
- Why: none stated; the writer omits the field or writes "none recorded".
- What would change it: none stated.
- Alternative: an all-files / changed-files switch. Source: decisions.md:1261-1262.

## D35: Documentation beside the code
- Decision: show a resolved name's signature, provenance and a short excerpt from the declaration as soon as it is underlined, in the free space beside the code aligned with the line, or a compact card above when space is tight; the source stays still. Type: decision. Source: decisions.md:1401-1404.
- Status: Accepted 2026-12-12; built.
- Why: reading often means checking several names in a row; the reader keeps their place; the parser already sees the declaration in the snapshot, so the text arrives with the links, with no language server and no request on pointer movement. Type: reason. Source: decisions.md:1415-1419.
- What would change it: none stated.
- Alternatives: none recorded.

## Considered and left out
- Fields outside the five, folded or dropped: D3 the found-index requirement (security.md 18, planned.md P-NAV-4) and measured evidence (`budgets.md`); D15 keyboard use (folded into Decision and What would change it); D24's settled open placements (history); D30 general rule that an agent can set whatever the owner can set about the window (dropped; see report).
- decisions.md:142-145 question: folded.
- decisions.md:151-154 index used automatically, build offered in one click: unbuilt, carried by planned.md P-NAV-3 and P-NAV-6.
- decisions.md:565-570 owner's key list (`c`, `q`, search): product, code (client/src/commands.ts) and using.md.
- decisions.md:573-579, 584-588 keys added in writing (`g`, `w`, `v`, `b`, `p`, blurb keys): product, code; `Shift-g` and `f` fold are not built and not decided: dropped (roadmap lines only).
- decisions.md:589-599 costs table: implemented rows are code; plain click and screen-reader mode are roadmap.md rows already.
- decisions.md:600-606 what D15 changed elsewhere: history; Vim kept as one alternative.
- decisions.md:1061-1073 D24 rows: product and code (client/src/viewer/render.ts); right-panel row superseded by D26.
- decisions.md:1079-1086 D24 still open: settled by D26 and D25; the two remaining are speculative and dropped.
- decisions.md:1158-1162 summary open-on-first-view, `i`, Escape: roadmap.md (summary box row); keys are code.
- decisions.md:1164-1167 what D26 needs from the model: history.
- decisions.md:1242-1246, 1251-1253 D29 defaults and agent parameters: code (client/src/Selectors.tsx; `show`); roadmap.md pickers row keeps the open question.
- decisions.md:1269-1287 D30 form and details: code (client/src/Explorer.tsx); roadmap.md file-filters row keeps the open question.
- decisions.md:1406-1413 D35 presentation: code (client/src/viewer/hover.ts); the HTML-as-text rule is security.md 19.
- code-intelligence.md:957-959 attaching an index is CLI-only: superseded by issue #260 (CLI and MCP); planned.md P-NAV-1 says so.

Handoffs: merged into the target specs.
