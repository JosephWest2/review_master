# Overview

Review Master is a local application for reviewing code submitted by a coding agent and exploring repositories on your own, using one viewer for both.

For installation and user guides, start at [README.md](../README.md). All pages are indexed in [docs/README.md](README.md).

## Architecture

```mermaid
flowchart LR
    agent["Coding agent"] -->|"Submit snapshot + reading list over MCP or CLI"| daemon["Review Master daemon (Rust)"]
    daemon -->|"reads objects, never checks out"| repo[("Git repository")]
    daemon <-->|"HTTP + live events"| ui["Review UI"]
    human["You"] -->|"read, check off, comment"| ui
    daemon -->|"Live feedback over MCP or CLI"| agent
```

## Priorities

Trade-offs follow the first four priorities in order (after correctness), and the fifth for everything agents read:

1. **Fast.** Every interaction has a [budget](budgets.md).
2. **Out of the box.** No configuration required before first use ([requirements](requirements.md#out-of-the-box)).
3. **Minimal.** Built for reading and reviewing, not editing; the UI shows only what a review needs.
4. **Good defaults, full configurability.** No required options. Every setting — plus review options and agent guidance — is configurable via Settings, CLI, or MCP ([D19](decisions/principles.md#d19-mechanism-in-the-core-behaviour-in-configuration)).
5. **Written for capable agents** ([D17](decisions/principles.md#d17-agent-facing-guidance-assumes-capable-agents)).

## Scope

**In scope:**
- Exploring any repository or directory, at any commit or working tree, alone or compared.
- Code reviews of a snapshot (optionally compared) over MCP or CLI, for committed or uncommitted work.
- Curated reading lists with free-form sections and notes, whole-file diffs with split toggle, and an explorer that reveals the open file.
- Highlighting and go-to-definition without a checkout or build, plus optional precise SCIP indexes.
- Blocking and non-blocking reviews, check-offs, live comments, and agent-driven locations, reading lists, and annotations.

**Out of scope:**
- Standalone questions, decisions, plans, and other non-code review types ([D34](decisions/principles.md#d34-project-scope)).
- Code editing (the viewer is read-only; agents edit code), terminals, debuggers, extensions, and source control operations.
- Hosting: it is a local tool and does not replace pull requests on a hosting service.

Requesting code changes from inside Review Master is under consideration ([D14](decisions/assistant.md#d14-changing-code-from-inside-review-master)).

## Foundational ideas

- A snapshot is the unit; a comparison is an optional layer ([D13](decisions/principles.md#d13-a-diff-is-a-layer)).
- Reading lists are curated in free-form sections, and reader-added items stay theirs ([D24](decisions/reading.md#d24-solid-code-a-plain-header-and-a-curated-reading-list), [D32](decisions/reviews.md#d32-the-sections-of-a-reading-list-are-free-form), [D33](decisions/reviews.md#d33-an-item-the-owner-added-is-the-owners)).
- Feedback is an append-only event log polled with a cursor ([D6](decisions/platform.md#d6-feedback-delivery)).
- Navigation is tiered and shows ranked lists instead of guessing ([D3](decisions/reading.md#d3-navigation-without-a-language-server)).
- A read-only client renders rows and tokens computed by one Rust daemon ([D2](decisions/platform.md#d2-code-viewer), [D5](decisions/platform.md#d5-one-rust-daemon), [D7](decisions/platform.md#d7-where-highlighting-happens)).
- Viewer tools are open to any agent ([D20](decisions/assistant.md#d20-the-viewers-tools-are-open-to-any-agent)).
- Exploring and reviewing are one system, and exploring carries no review status ([D22](decisions/reviews.md#d22-exploring-and-reviewing-are-one-system)).
