# Spec: docs/decisions/principles.md

Purpose: the decisions that govern the whole product: scope, snapshots, settings, guidance for agents, configuration. Projected lines: ~80 (5 entries × ~14 + heading/intro 4). Each entry uses the fields Decision / Status / Why / What would change it / Alternatives. AGENTS.md "The design" links D13, D17, D18, D19 here; keep the anchors.

## D12: Settings
- Decision: one registry of settings in the daemon; CLI, MCP tools, settings page and reference all come from it; any caller, agents included, changes any setting and it applies at once, with no confirmation. Type: decision. Source: decisions.md:419-429.
- Status: Accepted 2026-12-11; one point open (handoff to roadmap). Source: decisions.md:421.
- Why a registry: settings read ad hoc end up reachable from the UI only or the file only, and an agent cannot discover them; one declaration with a model-readable description makes "ask for it" work for every setting. Type: reason. Source: decisions.md:431-434.
- Why no confirmation: anyone with file-system access can edit the settings file, so a confirmation in one interface protects nothing; agents are cooperative, the same assumption as D4. Type: reason. Source: decisions.md:436-443.
- Kept instead: visibility, not permission: every change shows a notice with who made it and an undo, and is logged; a review records the policy and rubric it was submitted under. Type: requirement. Source: decisions.md:445-447.
- Model connections (once, here): the assistant is off until a connection is set up; nothing picks up a key or login found on the machine by itself; this is ordinary application behaviour, not a consent step; the connection is a setting an agent can set. Owner's reason: a key on someone's machine was not put there for this. Type: decision. Source: decisions.md:351-354, 462-467.
- What would change it: an agent seen loosening review rules to get its own work through; remedy is a confirmation on those settings only. Source: decisions.md:459-460.
- Alternatives: a guarded class (gate, rubric, policy, providers wait for one click), rejected as protecting nothing; only the person may make the first use of a found key, written in after a review and removed by the owner the same day. Source: decisions.md:436-438, 469-470.

## D13: A diff is a layer
- Decision: the unit is a snapshot (a commit or a working tree); a comparison is optional and adds a diff as a layer; one viewer, no diff mode. Type: decision. Source: decisions.md:496-499.
- Status: Accepted 2026-12-11; the control's form is D29. Source: decisions.md:491, 511-513.
- Why: exploring matters as much as reviewing and people move between them constantly; two modes would be two sets of behaviour; it costs nothing because highlighting, navigation, search and the assistant only need a snapshot. Type: reason. Source: decisions.md:501-505.
- Rules out: any component that needs a base to work. Type: requirement. Source: decisions.md:507-509.
- What would change it: nothing stated; write "nothing foreseen" (none in source).
- Alternative: build around a pair of commits, rejected for the reasons above. Source: decisions.md:493-494.

## D17: Agent-facing guidance assumes capable agents
- Decision: everything agents read or call assumes capable, trustworthy agents; guidance states goals and reasons; interfaces check facts; behaviour rules only for problems that recur, removed when they stop. Type: decision. Source: decisions.md:706-709.
- Status: Accepted 2026-12-11. Source: decisions.md:701.
- Why: instructions written for weak agents become noise or forbid the sensible thing; a mistake by a capable agent is caught by the review, which is what this tool is. Type: reason. Source: decisions.md:711-716.
- Covers: tool descriptions and schemas, CLI help, `get_guidelines` and default rubric, errors and warnings, prompts to a wrapped client, this repository's AGENTS.md, anything written into a repository's agent instructions. Type: requirement. Source: decisions.md:718-721.
- Tests a piece of guidance must pass, one line each: sensible to a far better agent; gives the reason; answers a problem seen more than once; a workaround lives in text, not the interface; short enough to be wanted. Type: requirement. Source: decisions.md:723-731.
- Still enforced and why it is not distrust: facts (missing commit or path refused); what a review is for (reader sees every changed line; the response is the reader's); hostile repository text; things outside the agent's control (idempotency keys, daemon-chosen wait lengths). Type: requirement. Source: decisions.md:733-742.
- Rules are added with a note of the problem and where it was seen, retried without on revision, deleted if the problem does not return. Type: requirement. Source: decisions.md:744-747.
- What would change it: agents becoming less trustworthy; the answer would be boundaries outside the agent (D4's hosting option), not longer instructions. Source: decisions.md:757-759.
- Alternative: step-by-step, warning-heavy guidance as older tools use, rejected above. Source: decisions.md:711-714.

## D19: Mechanism in the core, behaviour in configuration
- Decision: a small fixed set of mechanisms; the behaviour around them is data with good defaults a person (or repository) can change. Examples: option sets, guidance, selectors. Type: decision. Source: decisions.md:818-835.
- Status: From the owner 2026-12-11; option sets and guidance configurable today, selectors not built. Source: decisions.md:812-813.
- Why: a compiled-in default encodes today's way of working; configuration lets people move the tool as habits change, and lets guidance be trimmed without a release (D17). Type: reason. Source: decisions.md:837-841.
- Where the line is: contract = tool names and fields, events, stored model, snapshot and anchor formats; configuration = every word an agent is told, option sets, rubric and policy, timings, limits, keys, layout defaults. Test: if two reasonable people could want it different, it is configuration; if agents and UI must agree for anything to work, it is contract. Type: requirement. Source: decisions.md:843-854.
- Costs: defaults still carry the product; replaced text stops improving (settings show what differs, reset is one action); "what is my agent told" must have an exact answer (`rvw guidance show`). Type: reason. Source: decisions.md:856-864.
- What would change it: none stated; write "nothing foreseen".
- Alternative: compiled-in behaviour, rejected above. Source: decisions.md:837-839.

## D34: Project scope
- Decision: for now Review Master covers code review and code exploration; other review types are outside the project; can be reconsidered. Type: decision. Source: decisions.md:1381-1382.
- Status: Accepted 2026-12-12. Supersedes D8.
- Why: a standalone question, a plan or a design decision may need different presentation and answers; the owner would consider separate projects. Type: reason. Source: decisions.md:1384-1386.
- What stays: questions about code in comments; the planned assistant; options set by the submission (D18); one viewer with optional comparison. What changes: the queue holds code reviews; no work on question cards, other submission types or review plugins; existing store and saved reviews stay readable; a new abstraction needs a use in code review or exploration. Type: requirement. Source: decisions.md:1388-1397.
- What would change it: the owner reconsidering scope (source says "can be reconsidered"). Source: decisions.md:1382.
- Alternative: D8's manifests and custom renderers adding review types; set aside, no use in code review. Source: decisions.md:288-292.

## Considered and left out
- decisions.md:449-452 reader appearance (Commit Mono, One Dark, bundled fonts): product detail, code states the defaults (crates/server/src/settings/registry.rs); not part of the settings decision.
- decisions.md:454-457 review settings record in the header: product, using.md (ui.md:859 is its home).
- decisions.md:355-357 the exact checks used to list available connections: mechanism for an unbuilt feature; carried by planned.md via zero-setup.md (other agent).
- decisions.md:511-513 D13 proposed form: superseded by D29.
- decisions.md:515-517 D13 left open (comments while exploring): answered by D22.
- decisions.md:749-755 what D17 changed when adopted: history.
- decisions.md:866-868 D19 left open (guidance as named parts): speculative; it is text today.
- decisions.md:828-835 selector example detail: kept as one example word; selector design is D28/planned.md.

## Handoffs
- roadmap.md (open questions): D12's open point: whether the built-in assistant should show a one-click change for the few settings that run repository code or add a destination; recommendation is to narrow the assistant only; coding agents unaffected. Type: decision (open). Source: decisions.md:474-487.
- security.md: a stored key belongs to the address it was entered for and is never sent to another; keys can be set by an agent but are never returned by any path. Type: requirement. Source: decisions.md:447, 470-472.
- security.md: repository text is untrusted wherever it reaches a model; a repository's guidance reaches agents only through `get_guidelines`, marked as the repository's (the reason: a repository file could otherwise supply instructions). Type: requirement. Source: decisions.md:739-740, 1030.
