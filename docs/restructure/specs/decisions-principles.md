# Spec: docs/decisions/principles.md

Purpose: the decisions that govern the whole product: scope, snapshots, settings, guidance for agents, configuration. Each entry has only the five fields: Decision / Status / Why / What would change it / Alternatives. AGENTS.md "The design" links D13, D17, D18, D19 here; keep the anchors. Projected lines: ~79 (5 entries × ~15 with blanks + 4).

## D12: Settings
- Decision: one registry of settings in the daemon; CLI, MCP tools, settings page and reference all come from it; any caller, agents included, changes any setting and it applies at once, with no confirmation. The assistant is off until a connection is set up, nothing picks up a key or login found on the machine by itself, and the connection is a setting like any other. Type: decision. Source: decisions.md:351-354, 419-429, 462-467.
- Status: Accepted 2026-12-11; one point open (a roadmap.md open question). Source: decisions.md:421.
- Why: settings read ad hoc end up reachable from the UI only or the file only, and an agent cannot discover them; one declaration with a model-readable description makes "ask for it" work for every setting. A confirmation in one interface protects nothing, because anyone with file-system access can edit the settings file, and agents are cooperative (as in D4). A key on someone's machine was not put there for this. Type: reason. Source: decisions.md:431-443, 462-467.
- What would change it: an agent seen loosening review rules to get its own work through; the remedy is a confirmation on those settings only. Source: decisions.md:459-460.
- Alternatives: a guarded class (gate, rubric, policy, providers wait for one click): protects nothing, as above; only the person may make the first use of a found key: a confirmation step this decision rules out. Source: decisions.md:436-438, 469-470.

## D13: A diff is a layer
- Decision: the unit is a snapshot (a commit or a working tree); a comparison is optional and adds a diff as a layer; one viewer, no diff mode; nothing may need a base to work. Type: decision. Source: decisions.md:496-499, 507-509.
- Status: Accepted 2026-12-11; the control's form is D29. Source: decisions.md:491.
- Why: exploring matters as much as reviewing and people move between them constantly; two modes would be two sets of behaviour; it costs nothing because highlighting, navigation, search and the assistant only need a snapshot. Type: reason. Source: decisions.md:501-505.
- What would change it: nothing foreseen.
- Alternative: build around a pair of commits, rejected for the reasons above. Source: decisions.md:493-494.

## D17: Agent-facing guidance assumes capable agents
- Decision: everything agents read or call (tool descriptions and schemas, CLI help, guidelines and the default rubric, errors, prompts, this repository's AGENTS.md) assumes capable, trustworthy agents; guidance states goals and reasons; interfaces check facts; a behaviour rule is added only for a problem seen more than once and removed when the problem stops. Type: decision. Source: decisions.md:706-709, 718-721, 744-747.
- Status: Accepted 2026-12-11. Source: decisions.md:701.
- Why: instructions written for weak agents become noise or forbid the sensible thing; a mistake by a capable agent is caught by the review, which is what this tool is. Type: reason. Source: decisions.md:711-716.
- What would change it: agents becoming less trustworthy; the answer would be boundaries outside the agent (D4's hosting option), not longer instructions. Source: decisions.md:757-759.
- Alternative: step-by-step, warning-heavy guidance as older tools use, rejected above. Source: decisions.md:711-714.

## D19: Mechanism in the core, behaviour in configuration
- Decision: a small fixed contract (tool names and fields, events, the stored model, snapshot and anchor formats); everything two reasonable people could want different (what agents are told, option sets, rubric and policy, timings, limits, layout defaults, selectors) is configuration with good defaults a person or repository can change. Type: decision. Source: decisions.md:818-835, 843-854.
- Status: From the owner 2026-12-11; option sets and guidance configurable today, selectors not built. Source: decisions.md:812-813.
- Why: a compiled-in default encodes today's way of working; configuration lets people move the tool as habits change, and lets guidance be trimmed without a release (D17). Type: reason. Source: decisions.md:837-841.
- What would change it: nothing foreseen.
- Alternative: compiled-in behaviour, rejected above. Source: decisions.md:837-839.

## D34: Project scope
- Decision: for now Review Master covers code review and code exploration; other review types are outside the project; this can be reconsidered. Type: decision. Source: decisions.md:1381-1382.
- Status: Accepted 2026-12-12. Supersedes D8.
- Why: a standalone question, a plan or a design decision may need different presentation and answers; the owner would consider separate projects. Type: reason. Source: decisions.md:1384-1386.
- What would change it: the owner reconsidering scope. Source: decisions.md:1382.
- Alternative: D8's manifests and custom renderers adding review types: no use in code review. Source: decisions.md:288-292.

## Considered and left out
- Fields outside the five, folded or dropped: D12 "kept instead" (security.md 27 states it) and model connections (folded into Decision and Why); D13 "rules out" (folded into Decision); D17 covers (folded), the five tests for guidance, what is still enforced (requirements.md 6a, 6c, security.md, agents.md hold each), how rules are added (folded); D19 the contract line (folded) and costs; D34 what stays and what changes (AGENTS.md and the Decision carry it).
- decisions.md:449-452 reader appearance (Commit Mono, One Dark, bundled fonts): code states the defaults (crates/server/src/settings/registry.rs).
- decisions.md:454-457 review settings record in the header: product, using.md.
- decisions.md:355-357 the checks used to list available connections: mechanism for an unbuilt feature; dropped.
- decisions.md:511-513 D13 proposed form: superseded by D29.
- decisions.md:515-517 D13 left open (comments while exploring): answered by D22.
- decisions.md:749-755 what D17 changed when adopted: history.
- decisions.md:866-868 D19 left open (guidance as named parts): speculative; it is text today.
- decisions.md:828-835 selector example detail: selector design is D28/planned.md.

Handoffs: merged into the target specs.
