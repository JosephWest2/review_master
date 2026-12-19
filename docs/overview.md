# Overview

Review Master is one local application for reviewing a change an agent submits and for exploring
a code base. Both use the same viewer.

- **Reviewing.** An agent submits a snapshot, an optional comparison and a reading list. You read,
  comment and choose from the answers the submission offers.
- **Exploring.** Open a repository or a directory, search it and follow names. An agent can point
  out code and leave notes in your window.

Installing: [README](../README.md). What a person can do: [using.md](using.md). What works today:
[roadmap](roadmap.md). Decided future work: [planned.md](planned.md). Also
[requirements.md](requirements.md) and [budgets.md](budgets.md).

## Priorities

Five things decide trade-offs: the first four in this order, after correctness; the fifth for
everything agents read.

1. **Fast.** Every interaction has a [budget](budgets.md).
2. **Out of the box.** Nothing to configure before first use
   ([requirements](requirements.md#out-of-the-box)).
3. **Minimal.** It is for viewing and exploring code, not editing it. The UI shows what a review
   needs and little else.
4. **Good defaults, then full configurability.** No option is required. Every setting can be
   changed by asking an agent, through the CLI or MCP. The answers a review offers and the
   guidance agents get are configuration too ([D19](decisions/principles.md#d19-mechanism-in-the-core-behaviour-in-configuration)).
5. **Written for capable agents** ([D17](decisions/principles.md#d17-agent-facing-guidance-assumes-capable-agents)).

## Scope

In scope:
- Exploring any repository, at any commit or on disk, alone or compared, with no agent or review.
- Code reviews of a snapshot, optionally compared, over MCP or the CLI, of merged or uncommitted work.
- A curated reading list with free-form sections and notes.
- A whole-file diff with split view as a toggle, and an explorer that reveals the open file.
- Highlighting and go-to-definition with no checkout and no build.
- Blocking and non-blocking reviews, private check-offs, comments delivered live to agents.
- Location lists, tours and annotations from connected agents.

Deliberately left out:
- Standalone questions, decisions, plans and other review types ([D34](decisions/principles.md#d34-project-scope)).
- Typing code. The viewer is read-only; agents make changes.
- Terminals, debuggers, extensions and source control operations.
- Hosting. It is a local tool: the browser and the window run on the daemon's machine, and it does
  not replace a pull request on a hosting service.

Designed for and built later: see [planned.md](planned.md). Asking an agent for a change from
inside Review Master is under consideration ([D14](decisions/assistant.md#d14-changing-code-from-inside-review-master)).

## The ideas it rests on

- A snapshot is the unit; a comparison is optional: [D13](decisions/principles.md#d13-a-diff-is-a-layer).
- People and agents curate the reading list, in free-form sections: [D24](decisions/reading.md#d24-solid-code-a-plain-header-and-a-curated-reading-list), [D32](decisions/reviews.md#d32-the-sections-of-a-reading-list-are-free-form), [D33](decisions/reviews.md#d33-an-item-the-owner-added-is-the-owners).
- Feedback is an event log agents wait on with a cursor: [D6](decisions/platform.md#d6-feedback-delivery).
- Navigation comes in tiers, and gives lists rather than guesses: [D3](decisions/reading.md#d3-navigation-without-a-language-server).
- A read-only client draws rows and tokens the daemon computed: [D2](decisions/platform.md#d2-code-viewer), [D7](decisions/platform.md#d7-where-highlighting-happens).
- The viewer's tools are open to any agent: [D20](decisions/assistant.md#d20-the-viewers-tools-are-open-to-any-agent).
- One daemon owns the data and the work: [D5](decisions/platform.md#d5-one-rust-daemon).
- Exploring and reviewing are one system, and exploring has no status: [D22](decisions/reviews.md#d22-exploring-and-reviewing-are-one-system).
- Code review and exploration only: [D34](decisions/principles.md#d34-project-scope). The store and
  Git stay apart where that helps ([AGENTS.md](../AGENTS.md#the-design)).
