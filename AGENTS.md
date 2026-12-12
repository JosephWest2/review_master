# Review Master

Review Master is in its design phase. The documents under `docs/` are the source of truth, and there
is no code yet. Start with `docs/overview.md`.

- Technology choices are proposals until `docs/decisions.md` marks them accepted. Do not scaffold
  code for a proposed choice unless the task asks for a spike.
- This repository is public, at `github.com/JosephWest2/review_master`, under the Apache License 2.0.
  Work is planned and tracked in its GitHub issues.
- Diagrams are Mermaid blocks inside the markdown. Use only `flowchart`, `sequenceDiagram`,
  `stateDiagram-v2` and `erDiagram`, and check every block renders before committing:
  `scripts/check-diagrams`.
- Keep the documents consistent with each other. A change to the review model usually touches
  `docs/review-model.md`, `docs/mcp-api.md` and `docs/extensibility.md`.
- The unit is a snapshot of the code, and a comparison is optional. Nothing in the viewer, the
  index or the assistant may assume a diff exists. See D13 in `docs/decisions.md`.
- The answers a review offers are set by its submission. Do not build anything around a fixed
  pair such as accept and reject, or around a verdict on each file. See D18 in
  `docs/decisions.md`.
- The review core must stay independent of any one kind of review. See the rules at the end of
  `docs/extensibility.md`.
- Everything works with no configuration. A change that adds a required setting, a required
  install or a first-run question needs a default that removes it. See `docs/zero-setup.md`.
- MCP and the `rvw` command line are both first-class interfaces for agents. The command line
  offers every operation. MCP offers the ones an agent uses during a session. Do not describe an
  agent operation as available through MCP only, and list any new operation in the table in
  `docs/mcp-api.md` that says which are where.
- Keep mechanism and behaviour apart. Mechanisms (tools, events, the stored model) are fixed and
  few. What agents are told, what answers a review offers and what the defaults are belong in
  configuration, where a person can change them. See D19 in `docs/decisions.md`.
- Every setting is declared in the settings registry, so that it can be found and changed by an
  agent. Do not design a behaviour that is tunable only through the UI or only through a file. See
  `docs/configuration.md`.
- Anything written for agents to read or call (tool descriptions, guidelines, errors, prompts,
  schemas) assumes capable, trustworthy agents. State the goal and the reason, and leave the
  method to the agent. Add a rule only for a problem seen repeatedly, and prefer removing rules
  to adding them. See D17 in `docs/decisions.md`.
- Describe behaviour the way an application has it, not the way a legal document words it. "The
  assistant is off until you set up a connection" is the style. Consent dialogs, confirmations
  on settings and lists of things the program promises not to do are not. Settings are changed
  freely by the person and by agents, with no confirmation step (D12).
- Performance budgets in `docs/overview.md` are requirements. A change that affects one needs a
  measurement.
