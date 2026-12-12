# The review store and code snapshots

Review Master covers code review and exploration. The earlier proposal for standalone
questions, other review types and plugins was set aside on 2026-12-12. See
[D34](decisions.md#d34-project-scope). You can read the earlier proposal with
`git show 121cefb:docs/extensibility.md` if that decision is revisited.

## What the boundary does today

A person can read a review without a comparison. They can also open a repository without
a review. Both paths use the same snapshots, file locations and code viewer.

```mermaid
flowchart LR
    api["Agent and viewer operations"] --> store["Review store"]
    store -->|"Prepare a revision and map anchors"| code["Code snapshots"]
    api -->|"Explore a repository"| code
    code --> git["Git objects and captured files"]
    store --> db["Reviews, reading lists, threads and events"]
```

- The store in `crates/core` owns revisions, check-offs, threads, response options and
  delivery. Reading lists and comments can belong to a repository on their own.
- The code layer in `crates/git` prepares snapshots and comparisons, checks paths and
  ranges, calculates coverage and maps anchors between revisions. It pins committed
  snapshots and keeps captured content available for later reading.
- The daemon exposes those operations to the client, CLI and MCP. The viewer uses the
  same file and row data while reading a review and while exploring.

## Compatibility

The store calls the code layer through the existing `Kind` interface. Saved records keep
their `code` identifier, payloads, targets and anchors. The interface is internal.
It does not commit the project to a plugin API or to another implementation.

Keep the boundary where it serves the code workflows. Changes to it should be motivated
by a real review or exploration case. For example, a new way to represent a deleted line
needs to work when a reader revisits an old revision. It need only describe locations
in code.

See [the review model](review-model.md), [code intelligence](code-intelligence.md)
and [the agent interface](mcp-api.md).
