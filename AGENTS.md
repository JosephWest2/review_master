# Review Master

Review Master is being built. The documents under `docs/` are the design and the source of truth
for behaviour. Start with `docs/overview.md`.

## Building it

- Work is planned and tracked in GitHub issues. The MVP is issue #1, which lists the work items in
  order, what "done" means, and the choices the MVP is built on. Several of those choices are still
  marked as proposed in `docs/decisions.md`. Build on them as issue #1 says, and keep each behind
  an interface where that is cheap.
- One issue is one pull request. The branch name describes the work and carries no tool or vendor
  prefix. The pull request says `Closes #N`, what was built, how it was tested, and anything the
  design left open that had to be decided.
- Where code and a document disagree, fix one of them in the same pull request and say which.
  Where the design leaves a case open, choose the simplest behaviour and write it into the
  document.
- Behaviour comes with tests, and the checks named in the issue pass before a pull request is
  opened. Measurements that an issue asks for go in the pull request as numbers.
- Nothing may need a compiler, a language server or another toolchain at run time. See
  `docs/zero-setup.md`.
- Keep machine names, user names and home directory paths out of commits, issues and pull
  requests.

## Development

Run these commands at the repository root on Linux or macOS. Use GNU Make, rustup and
Node 22.12+ with npm. `rust-toolchain.toml` pins Rust 1.95.0 with rustfmt and Clippy. Make
installs the locked client dependencies and rebuilds changed assets before Cargo embeds them.
Run `make client` before using Cargo or rust-analyzer directly, including after client edits.

| Command | Result |
| --- | --- |
| `make build` | Builds the release workspace. Copy just `target/release/rvw` to run it. |
| `make test` | Runs all workspace tests, including a CLI smoke test with a temporary home and empty PATH. |
| `make lint` | Checks Rust formatting, Clippy, client formatting, Biome lints and TypeScript types. Warnings fail the checks. |
| `make notices` | Generates `THIRD-PARTY-NOTICES.txt` for host Rust dependencies and production npm packages. |

CI runs all four commands on Linux and macOS. Keep both lockfiles in version control.

Run `target/release/rvw serve` in the foreground and open `http://127.0.0.1:4810/`. Bare
`target/release/rvw` starts the daemon in the background. Help and version work offline.
Use `target/release/rvw stop` to stop either kind. Running the rebuilt binary replaces an
older daemon or a different build of the same version. A newer daemon stays up. Set
`RVW_PORT` to change the port, for example `RVW_PORT=4811 target/release/rvw serve`.
There is one daemon per data directory. Tests use temporary homes and OS-assigned ports
(`RVW_PORT=0`), so other checkouts and a running daemon can share the machine.
Detached stderr goes to `daemon.log` in the data directory (1 MiB limit).

A GET never changes state. Keep all HTTP routes behind the shared loopback request checks.

The Cargo workspace is rooted here. `crates/rvw` owns command dispatch, per-user files and
daemon startup. `crates/server` owns the loopback HTTP service and embeds `client/dist`.
`crates/core` (`rvw-core`) is for the review model and store, `crates/git` for repository reads and
snapshots, and `crates/intelligence` for parsing and navigation. The TypeScript and SolidJS
client starts at `client/src/index.tsx`. For client-only work, `npm --prefix client run dev`
starts Vite after the first build.

## The design

- Technology choices are proposals until `docs/decisions.md` marks them accepted. A measurement is
  what changes one.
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
