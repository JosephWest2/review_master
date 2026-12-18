# Spec: docs/decisions/assistant.md

Purpose: agents in the viewer and the built-in assistant: who answers, how it connects, where answers appear, voice, changing code. Each entry has only the five fields: Decision / Status / Why / What would change it / Alternatives. Most of this is unbuilt; mechanism and requirements go to planned.md. Projected lines: ~109 (7 entries × ~15 with blanks + 4).

## D10: Assistant runtime
- Decision: offer both ways to connect and let the person pick: a coding agent's own client run as a subprocess and given the tools over MCP, or a small loop in the daemon against provider APIs (API key or local model). Nothing is used until a connection is chosen (D12; link it). Type: decision. Source: decisions.md:341-344.
- Status: From the owner 2026-12-11; not built; per-client checks open (planned.md P-AST-29, P-AST-30; link them).
- Why: the tools are defined once and served by the daemon, so both options share the read tools, handles, location check and viewer tools and differ only in what runs the conversation; serving them over MCP is the same mechanism outside agents use (D20). Type: reason. Source: decisions.md:346-349.
- What would change it: no client passing the checks drops the wrapped-client option; if the wrapped client proves fast enough and is what people pick, the daemon's loop may not be worth keeping for more than one provider. Source: decisions.md:394-397.
- Alternatives (as the two options' costs): the daemon loop needs an API key many lack and a loop maintained per provider; a wrapped client is slower, uses more tokens, needs its tools reliably off, and depends on each agent's terms. Source: decisions.md:336-339.

## D11: Voice providers
- Decision: a provider interface in the daemon; the default per platform is the best option that keeps audio on the machine (the operating system's recogniser where good, a local model elsewhere); a cloud provider only when selected; all configurable. Type: decision. Source: decisions.md:410-412.
- Status: Proposed; not built.
- Why: privacy and no download by default; review speech is full of identifiers. Type: reason. Source: decisions.md:405-407, 414.
- What would change it: per-platform measurements of latency, accuracy on review speech, and model size; which browsers offer on-device recognition; whether the OS recogniser is reachable from the daemon or only from the shell. Source: decisions.md:414-417.
- Alternatives: OS recognition (not on every platform; needs a native process with microphone permission); local model (download, speed depends on the machine); cloud API (needs a key, audio leaves the machine); browser recognition (missing in some browsers, some send audio to a server). Source: decisions.md:403-408.
- Writer note: these alternatives are the one copy; voice material on planned.md links here.

## D14: Changing code from inside Review Master
- Decision: none yet; a possibility, not a requirement; review and exploration have priority. If taken, it is a separate role (the worker), distinct from the read-only assistant, and every result comes back as a diff in the viewer. Type: decision. Source: decisions.md:520-521, 537-539.
- Status: Under consideration.
- Why (for and against): you read and agents write, so asking for the next change where you read keeps the loop in the viewer; but everything else here cannot change your code, and this brings permissions, collisions with agents in the tree, and a pull towards being an agent front end. Type: reason. Source: decisions.md:527-535.
- What would change it: using the review and exploration loop for real and seeing how often the next step is a small change request, and how awkward it is to make elsewhere. Source: decisions.md:545-546.
- Alternatives: none recorded beyond not doing it.

## D16: Who answers a question
- Decision: a built-in assistant is required, because quick one-off questions about a code base are worth answering without leaving the window; the viewer's tools are open to every agent (D20), so the assistant is one caller among them; a question for the submitting agent is a comment (D25). Type: decision. Source: decisions.md:610-613, 688-692, 1116.
- Status: From the owner 2026-12-11; routing of `q` superseded by D27 and D25.
- Why the author still matters: questions about intent only the author can answer; questions about the code as it is any reader can answer, much of it without a model; an author is not a neutral witness of its own work, so for "is this right?" a second reader answers better. Type: reason. Source: decisions.md:627-630, 664-666.
- What would change it: none stated.
- Alternatives: built-in model only (guesses at intent); agents only (answers take an agent's turn, come only if it is listening, and spend the author's context). Source: decisions.md:636-645.

## D20: The viewer's tools are open to any agent
- Decision: the tools that drive the viewer are the design; any agent can call them, including one started elsewhere; the built-in assistant is another caller and has one more, `draft_comment`. An agent can leave annotations on code. Type: decision. Source: decisions.md:879-882, 893-895.
- Status: From the owner 2026-12-11; built except `draft_comment`.
- Why: the agent you already work with has the context and is already paid for, so reading help needs no model or key inside Review Master; the infrastructure is built once. Type: reason. Source: decisions.md:888-891.
- What would change it: none stated.
- Alternatives: the tools as the built-in assistant's private equipment (outside agents would need a model inside Review Master); an offer to accept before a move (a move is undone with one key). Source: decisions.md:875-877, 903.

## D27: Questions are answered where they are asked
- Decision: `q` opens a question box at the target and the answer appears in it (several at once, each keeping its answer); a second key asks about the target in the chat with the place attached; `a` opens the chat. A box and a chat message are one thing: a conversation that may have a place attached. Type: decision. Source: decisions.md:1176-1182, 1189-1191.
- Status: From the owner 2026-12-11; not built; the second key (`Shift-q`) is proposed.
- Why: reading an answer in a panel means looking back and forth and needs the panel open; questions in one chat run together. Type: reason. Source: decisions.md:1184-1187.
- What would change it: none stated.
- Alternatives: answer every question in the chat (above); a box that can go to the submitting agent (a box never changes kind, D25). Source: decisions.md:1173-1174, 1193-1195.

## D28: Model, effort and selectors are set in the assistant panel
- Decision: the panel, beside the message box, picks model, effort and the person's selectors (drop-downs with any number of options); a question box is never configured when opened; it uses either the panel's choices (default) or its own defaults, chosen by a setting. Type: decision. Source: decisions.md:1203-1212.
- Status: From the owner 2026-12-11; settings declared, panel not built.
- Why: pressing `q` then choosing a model would be a nuisance; some want quick questions on a faster model or shorter style. Type: reason. Source: decisions.md:1207-1212.
- What would change it: none stated.
- Alternative: a pair of buttons for a selector (a list allows any number). Source: decisions.md:1205-1206.

## Considered and left out
- decisions.md:667-670 D16 risk "a question must not start work": it sets no rule (guidance only if it keeps happening, per D17); dropped.
- Fields outside the five, folded or dropped: D10 "must satisfy" (planned.md P-AST-29, P-AST-30; linked from Status); D14 shape if taken (folded into Decision); D16 "a question must not start work" (see report); D20 the seven reasons for the built shape (code; security.md 26 for access); D27 the D16 replacement (folded into Alternatives) and how an answer is found again (code when built); D28 limits (effort only where the connection has it; no picker where the client has no per-request choice: planned.md when built).
- decisions.md:333-334 question: folded.
- decisions.md:351-358 no silent connection and the list-building checks: stated once in D12 (principles spec); checks are unbuilt mechanism (planned.md).
- decisions.md:374-385 the survey of agent clients: dated vendor evidence.
- decisions.md:386-388 billing with `ANTHROPIC_API_KEY`: dated vendor behaviour.
- decisions.md:390-392 Claude Code terms vs lock-down: open question already in roadmap.md.
- decisions.md:541-543 D14 "what is done now": unchecked claim about code; speculative.
- decisions.md:620-623 owner's observation (five agents each waiting): folded into D16's reason.
- decisions.md:647-663 what option B changes, time-to-answer and resume risks: a rejected option and a route superseded by D27.
- decisions.md:672-697 not yet worked out for B and proposed routing of `q`: superseded by D20 and D27.
- decisions.md:908 viewer tools in M2: history.
- decisions.md:919-920 D20 not settled (annotation retention, own annotations): speculative.
- decisions.md:1214-1216 proposed setting names: code (crates/server/src/settings/registry.rs).
- assistant.md:23-26 `q` routing: superseded by D27.
- roadmap.md:283-286 open questions on D14 and "where q goes": D14 kept here; "where q goes" is answered by D27, and the roadmap drops that row.

Handoffs: merged into the target specs.
