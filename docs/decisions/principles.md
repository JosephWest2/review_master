# Decisions: principles

The decisions that govern the whole product: scope, snapshots, settings, guidance for agents and
configuration. The [index](README.md) lists every decision.

## D12: Settings

**Decision.** One registry of settings in the daemon. The command line, the MCP tools and the
settings reference all come from it. Any caller, agents included, can change any setting, and the
change applies at once with no confirmation. The assistant is off until a connection is set up,
nothing picks up a key or login found on the machine by itself, and the connection is a setting
like any other.

**Status.** Accepted 2026-12-11. One point is open (see the [roadmap](../roadmap.md)). A general
settings page is not built; the window's appearance settings read the registry.

**Reason.** Settings read ad hoc end up reachable only from the UI or only from the file, and an
agent cannot find them. One declaration with a description a model can match makes "ask for it"
work for every setting. A confirmation in one interface protects nothing, because anyone with
access to the files can edit the settings file, and agents are cooperative (D4). A key on
someone's machine was not put there for this.

**What would change it.** An agent seen loosening review rules to get its own work through. The
remedy would be a confirmation on those settings only.

**Alternatives.** A guarded class, where changes to the gate, rubric, policy and providers wait
for one click: protects nothing, as above. Only the person may make the first use of a key found
on the machine: a confirmation step this decision rules out.

## D13: A diff is a layer

**Decision.** The unit is a snapshot: one commit or a working tree. A comparison with a second
snapshot is optional and adds a diff as a layer. There is one viewer with no diff mode, and
nothing may need a base to work.

**Status.** Accepted 2026-12-11. The control's form is [D29](reading.md#d29-a-compact-comparison-control-that-agents-can-set).

**Reason.** Exploring a code base matters as much as reviewing a change, and people move between
the two constantly. Two modes would be two sets of behaviour to learn and build. It costs nothing,
because highlighting, navigation, search and the assistant only need a snapshot.

**What would change it.** Nothing foreseen.

**Alternatives.** An architecture built around a pair of commits, rejected for the reasons above.

## D17: Agent-facing guidance assumes capable agents

**Decision.** Everything agents read or call assumes capable, trustworthy agents: tool
descriptions and schemas, command-line help, guidelines and the default rubric, errors, prompts
and this repository's `AGENTS.md`. Guidance states goals and reasons, and interfaces check facts.
A rule about behaviour is added only for a problem seen more than once, and removed when the
problem stops.

**Status.** Accepted 2026-12-11.

**Reason.** Instructions written for weak agents become noise, or forbid the sensible thing. A
capable agent given a goal and a reason that still makes a mistake is corrected by the review,
which is what this tool is.

**What would change it.** Agents becoming less trustworthy. The answer would then be boundaries
outside the agent, such as D4's hosting option, not longer instructions.

**Alternatives.** Step-by-step, warning-heavy guidance as older tools use, rejected above.

## D19: Mechanism in the core, behaviour in configuration

**Decision.** A small fixed contract: the tools' names and fields, the events, the stored model,
and the snapshot and anchor formats. Anything two reasonable people could want different is
configuration with good defaults that a person or repository can change: what agents are told,
option sets, rubric and policy, timings, limits, layout defaults and selectors.

**Status.** From the owner 2026-12-11; the exact line between contract and configuration is
proposed. Option sets and guidance are configurable today. Selectors are not built.

**Reason.** A compiled-in default encodes today's way of working. Configuration lets people move
the tool as their habits change, and lets guidance be trimmed without a release (D17).

**What would change it.** Nothing foreseen.

**Alternatives.** Compiled-in behaviour, rejected above.

## D34: Project scope

**Decision.** For now Review Master covers code review and code exploration. Other review types
are outside the project. This can be reconsidered.

**Status.** Accepted 2026-12-12. Sets aside D8.

**Reason.** A standalone question, a plan or a design decision may need different ways to present
the work and gather an answer. The owner would consider separate projects for those.

**What would change it.** The owner reconsidering scope.

**Alternatives.** D8's manifests and custom renderers adding review types: no use in code review.
