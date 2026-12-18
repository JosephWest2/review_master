# Spec: docs/decisions/assistant.md

Purpose: agents in the viewer and the built-in assistant: who answers, how it connects, where answers appear, voice, changing code. Projected lines: ~105 (7 entries × ~14 + 4). Most of this is unbuilt: keep what was decided and what it must satisfy; mechanism goes to planned.md.

## D10: Assistant runtime
- Decision: offer both ways to connect and let the person pick: a coding agent's own client run as a subprocess and given the tools over MCP, or a small loop in the daemon against provider APIs (API key or local model). Nothing is used until a connection is chosen (stated once in D12; link it). Type: decision. Source: decisions.md:341-344.
- Status: From the owner 2026-12-11 (both ways); not built; per-client checks open.
- Why: the tools are defined once and served by the daemon, so both options share the read tools, handles, location check and viewer tools and differ only in what runs the conversation; serving them over MCP is the same mechanism outside agents use (D20). Type: reason. Source: decisions.md:346-349.
- Must satisfy before a client's option ships: its terms allow another tool to run the client on the person's own login (read again for each agent; if no, that agent is not offered); it passes the lock-down list (built-in tools off, no user configuration, empty directory, no provider keys in its environment, no stray session file, its own credential); its added time to first action and tokens per request are measured. Type: requirement (unbuilt). Source: decisions.md:359-372.
- What would change it: no client passing the checks drops the second option (key or local model only); if the wrapped client proves fast enough and is what people pick, the daemon's loop may not be worth keeping for more than one provider. Source: decisions.md:394-397.
- Alternatives (as the two options' costs): daemon loop needs an API key many lack and a loop maintained per provider; a wrapped client is slower, uses more tokens, needs its tools reliably off, and depends on each agent's terms. Source: decisions.md:336-339.

## D11: Voice providers
- Decision (proposed): a provider interface in the daemon; the default per platform is the best option that keeps audio on the machine (the operating system's recogniser where good, a local model elsewhere); a cloud provider only when selected; all configurable. Type: decision. Source: decisions.md:410-412.
- Status: Proposed; not built.
- Why: privacy and no download by default; review speech is full of identifiers. Type: reason. Source: decisions.md:405-407, 414.
- What would change it: per-platform measurements of latency, accuracy on review speech, and model size fix the defaults; which browsers offer on-device recognition; whether the OS recogniser is reachable from the daemon or only from the shell. Source: decisions.md:414-417.
- Alternatives: OS recognition (not on every platform; needs a native process with microphone permission); local model (download, speed depends on the machine); cloud API (needs a key, audio leaves the machine); browser recognition (missing in some browsers, some send audio to a server). Source: decisions.md:403-408.
- Writer note: the options table is the one copy; voice material on planned.md links here (voice.md:51-54 duplicated it).

## D14: Changing code from inside Review Master
- Decision: none yet; a possibility, not a requirement; review and exploration have priority. Type: decision. Source: decisions.md:520-521.
- Status: Under consideration.
- For: you read and agents write; asking for the next change where you read keeps the loop in the viewer, and small requests from a selection are natural there. Against: everything else here cannot change your code; it brings permissions, collisions with agents in the tree, and a pull towards being an agent front end. Type: reason. Source: decisions.md:527-535.
- Shape if taken: a separate role (the worker) distinct from the read-only assistant, and every result comes back as a diff in the viewer. Type: decision (unbuilt). Source: decisions.md:537-539.
- What would decide it: using the review and exploration loop for real and seeing how often the next step is a small change request, and how awkward it is to make elsewhere. Source: decisions.md:545-546.

## D16: Who answers a question
- Decision: a built-in assistant is a requirement, because quick one-off questions about a code base are worth answering without leaving the window; the viewer's tools are open to every agent (D20), so the assistant is one caller among them; a question for the submitting agent is a comment (D25). Type: decision. Source: decisions.md:610-613, 688-692, 1116.
- Status: Settled 2026-12-11; routing of `q` superseded by D27 and D25.
- Why the author still matters: questions about intent (why this way, what else was tried) only the author can answer; questions about the code as it is any reader can answer, much of it without a model. An author is not a neutral witness of its own work, so for "is this right?" a second reader answers better. Type: reason. Source: decisions.md:627-630, 664-666.
- A question must not start work; add guidance only if agents keep replying to "why?" by rewriting the code (D17). Type: requirement. Source: decisions.md:667-670.
- What would change it: none stated.
- Alternatives: built-in model only (provider interface, keys and loop inside Review Master; guesses at intent); agents only, recommended but not taken (answers take an agent's turn and come only if it is listening; spends the author's context). Source: decisions.md:636-637, 640-645.

## D20: The viewer's tools are open to any agent
- Decision: the tools that drive the viewer are the design; any agent can call them, including one started elsewhere; the built-in assistant is another caller and has one more, `draft_comment`. An agent can leave annotations on code. Type: decision. Source: decisions.md:879-882, 893-895.
- Status: From the owner 2026-12-11; built (`get_context`, `show`, `annotate`), `draft_comment` not built.
- Why: the agent you already work with has the context and is already paid for, so reading help needs no model or key inside Review Master; the infrastructure is built once. Type: reason. Source: decisions.md:888-891.
- Reasons for the built shape, one line each: three tools because each costs context in every session; snapshot-reading tools off by default for outside agents because they have their own; a call acts at once because the agent is doing what you asked and a move is undone with one key; acts on the window used last because "my rvw window" needs no id; locations checked against quoted text because the agent's copy may differ; annotations in named, labelled sets kept by the daemon so they can be hidden, stepped through and cleared; an item note is an annotation (one concept). Type: reason. Source: decisions.md:901-907.
- What would change it: none stated.
- Alternative: the tools as the built-in assistant's private equipment, outside agents later; and an offer-to-accept before a move (replaced). Source: decisions.md:875-877, 903.

## D27: Questions are answered where they are asked
- Decision: `q` opens a question box at the target and the answer appears in it (several at once, each keeping its answer); a second key asks about the target in the chat with the place attached; `a` opens the chat. A box and a chat message are one thing: a conversation that may have a place attached. Type: decision. Source: decisions.md:1176-1182, 1189-1191.
- Status: From the owner 2026-12-11; not built; the second key (`Shift-q`) is proposed.
- Why in place is the default: reading an answer in a panel means looking back and forth and needs the panel open; questions in one chat run together. Finding an answer again is handled by the marker, the strip mark and a notice. Type: reason. Source: decisions.md:1184-1187.
- Replaces D16's proposal that a box could also go to the submitting agent; a box never changes kind (D25). Type: decision. Source: decisions.md:1193-1195.
- What would change it: none stated.
- Alternative: answer every question in the chat. Source: decisions.md:1173-1174.

## D28: Model, effort and selectors are set in the assistant panel
- Decision: the panel, beside the message box, picks model, effort and the person's selectors (drop-downs with any number of options); a question box is never configured when opened; it uses either the panel's choices (default) or its own defaults, chosen by a setting. Type: decision. Source: decisions.md:1203-1212.
- Status: From the owner 2026-12-11; settings declared (`assistant.inline`, `assistant.inline_defaults` in crates/server/src/settings/registry.rs), panel not built.
- Why: pressing `q` then choosing a model would be a nuisance; some want quick questions on a faster model or shorter style. Type: reason. Source: decisions.md:1207-1212.
- Limits: effort applies only where the connection has such a setting; a wrapped client with no per-request model choice shows what it uses and offers no picker. Type: limit (unbuilt). Source: decisions.md:1218-1219.
- What would change it: none stated.
- Alternative: a pair of buttons for a selector (a list allows any number). Source: decisions.md:1205-1206.

## Considered and left out
- decisions.md:333-334 question: folded.
- decisions.md:351-358 no silent connection and the list-building checks: stated once in D12 (principles spec); checks are unbuilt mechanism (zero-setup/planned owner).
- decisions.md:374-385 the 2026-12-11 survey of agent clients: cut per brief (dated vendor evidence).
- decisions.md:386-388 billing with `ANTHROPIC_API_KEY`: dated vendor behaviour; dropped with the survey.
- decisions.md:390-392 Claude Code terms vs lock-down: open question already in roadmap.md:289; not repeated.
- decisions.md:541-543 D14 "what is done now": unchecked claim about code; speculative.
- decisions.md:620-623 owner's observation (five agents each waiting): folded into D16's reason.
- decisions.md:647-656 what option B changes: a rejected option; history.
- decisions.md:659-663 time-to-answer and resume risks: belong to routing to the submitting agent, superseded by D27; dropped (see conflict note).
- decisions.md:672-686 not yet worked out for B: moving the view settled by D20; M2/M5 roadmap bullet is history; lock-down of an attached answering session and snapshot-carrying questions apply to a superseded route: dropped.
- decisions.md:694-697 proposed routing of `q`: superseded by D27.
- decisions.md:908 viewer tools in M2: history.
- decisions.md:919-920 D20 not settled (annotation retention, own annotations): speculative; dropped.
- decisions.md:1214-1216 proposed setting names: code (crates/server/src/settings/registry.rs:582-593).
- assistant.md:23-26 `q` routing: superseded by D27; duplicate of roadmap row.
- roadmap.md:283-286 open questions on D14 and "where q goes": D14 kept here; see conflict note below.

Conflict for the lead: decisions.md:1193-1195 (D27) says a question box no longer goes to the submitting agent, while roadmap.md:286 still asks whether the blurb should also offer it. Not resolved here; the roadmap owner should either drop the row or the owner reopens D27.

## Handoffs
- security.md: an agent with the token can see what you have open and move your view; accepted because it already runs as you. Text an agent sends appears unasked, labelled with its source and rendered as restricted Markdown. Type: requirement. Source: decisions.md:912-917.
- security.md: the wrapped client's lock-down list (link D10 here as the decision; list lives on planned.md or security.md, one copy). Type: requirement. Source: decisions.md:368-371.
- planned.md: `draft_comment` for the built-in assistant puts a draft in front of you to post or discard. Type: unbuilt. Source: decisions.md:881-882.
