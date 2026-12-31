# Review Master

Review Master is a local application for code review and exploration. Start with
`docs/overview.md`. For what is built, the code and its tests are the source of truth. The
documents under `docs/` hold what the code cannot say: what a person can do in each area, in
brief; requirements a change must keep and the reasons that matter; decisions; measurements
against the budgets; and what is decided about work not yet built. `docs/using.md` holds
what works today, `docs/roadmap.md` what is next and the open questions. The MVP acceptance flow is in
`desktop/acceptance.mjs` and results are in `docs/budgets.md`. Standalone questions,
decisions, plans and other review types are out of scope for now (D34).

## Building it

- Work is planned and tracked in GitHub issues. The MVP is issue #1, which lists the work items in
  order, what "done" means, and the choices the MVP is built on. Several of those choices are still
  marked as proposed in `docs/decisions/README.md`. Build on them as issue #1 says, and keep each
  behind an interface where that is cheap.
- One issue is one pull request. The branch name describes the work and carries no tool or vendor
  prefix. The pull request says `Closes #N`, what was built, how it was tested, and anything the
  design left open that had to be decided.
- An issue or pull request about the built-in parser carries the `parser` label: highlighting,
  navigation, hover text, the index behind them, and the pages under `docs/parser-support/`.
- Where code and a document disagree, fix one of them in the same pull request and say which.
  Usually that means correcting or deleting the document's sentence. Where the design leaves a
  case open, choose the simplest behaviour and cover it with a test. Write it into a document
  only if it is a requirement or a choice someone would otherwise undo.
- Behaviour comes with tests, and the checks named in the issue pass before a pull request is
  opened. Measurements that an issue asks for go in the pull request as numbers.
- The installed app uses Git 2.36 or newer for repositories. Keep compilers, language
  servers and project toolchains out of the runtime requirements. See
  `docs/requirements.md#out-of-the-box`.
- Keep machine names, user names and home directory paths out of commits, issues and pull
  requests.

## Tests and CI time

A test earns its place by guarding a requirement or a case that real use has shown. The right form
is the cheapest one that still guards it, and a pull request that makes CI noticeably slower says
so, with the number.

Tests here grew by habit instead: about 60 processes started to check input validation one case at
a time, where one table over the shared checks does the same; real 15-second waits; 140,000 real
files built (about 85 s on each macOS run) where a simulated listing checks the same limit; the
same reader checks in both Electron and Chrome; one long desktop script whose first failure hides
the rest; four copies of one Git helper; a test for each edge case a review round constructed
without evidence from real code; and macOS runs left going after a newer push replaced them.

The directed form is one test per case the feature exists for, such as the navigation fixtures in
`crates/server/tests/navigation/`: one source file per case. Delete a test that guards nothing a
requirement or real use needs.

## Keeping the machine you work on untouched

The tool being built installs itself into agent clients, listens on a port and stores keys. An
agent building or reviewing it is usually running on a machine where the same tool, or the agent's
own client, is in real use. So nothing from this project may touch the real environment:

- Never run `rvw install`, `rvw uninstall`, `rvw open`, `rvw config`, the daemon, the desktop
  shell or any test or probe against the real home directory or on port 4810.
- Every run gets a temporary `HOME`, every XDG directory (including `XDG_RUNTIME_DIR`), every
  client home override (`CODEX_HOME`, `GEMINI_CLI_HOME`, `CLAUDE_CONFIG_DIR` and Antigravity's), an
  unused `RVW_PORT`, and a fake `xdg-open` and `open` first on `PATH`. Keep temporary homes on
  short paths, because a Unix socket path has a length limit.
- A temporary `HOME` does not isolate Java tools: the JVM takes the home directory from the user
  database. Also pass `-Duser.home` and `-Djava.io.tmpdir`, and give Maven or Gradle its own cache.
- The system keyring must not be read or written. The daemon stores provider keys there. A process
  that could set a key runs with a cleared environment and no `DBUS_SESSION_BUS_ADDRESS` or real
  `XDG_RUNTIME_DIR`, or against a private session bus with a throwaway keyring.
- Anything that needs the default port runs in a private network namespace.
- The desktop shell is tested headless, with its user data directory in a temporary directory.
  Desktop entries, URL handlers and icons are written under a temporary prefix.
- Stop every process you start, and do not launch real agent clients.
- Leave a shared compiler cache server alone. For an isolated build, set `RUSTC_WRAPPER=` (empty).
- The machine is usually in use by a person and by other agents. Run builds, comparisons over
  whole source trees and compiler oracles under a memory and CPU cap that leaves it usable, a few
  jobs at a time and one tree at a time. Whoever starts several agents puts them under one cap
  together and limits how many do heavy work at once.
- A comparison on real code writes tens of gigabytes of dumps and build directories. Remove each
  as soon as nothing later needs it, and all of them at the end, along with `target/` and
  `node_modules` in a checkout whose work has merged. Whoever starts agents checks the disk
  afterwards instead of relying on their reports.
- Before and after a round of work, check that the real agent client configuration files have no
  entry for this tool, that no `rvw` process is running, that nothing listens on 4810, and that
  the isolated runs had no access to the real keyring. Check isolation without querying it.

## How a pull request gets merged

- One agent implements an issue. A different agent, started fresh and given the pull request, what
  was asked and any earlier findings (not the implementer's own summary), reviews it by reading and
  running the code in its own clone. It tries the cases the issue names, removes guards to see
  whether a test fails, and runs the suite several times.
- A finding is a **blocker** when it lets the wrong party act or read, exposes a key, loses or
  corrupts data or configuration, gives a wrong answer silently, fails a "Done when" item of the
  issue, or fails in ordinary use on Linux or macOS. Everything else is a follow-up.
- A finding that asks for a new parser or navigation case is a follow-up. It stays a blocker when
  the pull request itself makes an answer wrong that was right, or a list, before, in a form the
  pull request set out to handle or already handled. A case it did not touch that was already
  wrong, or a form nobody has shown evidence for, is the follow-up. A new case is taken on with
  evidence: an example from real code, or a navigation fixture in `crates/server/tests/navigation/`
  showing the wrong answer. Review findings about forms that searches of real code never showed
  once produced about 2,300 lines of navigation code.
- A known wrong answer gets fixed. Where its fix, or any other piece of work, would add a lot of
  scope, stop and bring the owner what it would cost and why before building it.
- A parser pull request that is a clear improvement merges when a fresh review's comparison on real
  projects is clean: no new wrong jump and no correct answer lost. Built examples that still go
  wrong are written into the follow-ups issue as known wrong answers, with their reproductions,
  and are fixed later. The checks still have to pass.
- A fix round fixes blockers and nothing else. Follow-ups go into an issue named for the pull
  request. Bundling small improvements into a fix round has repeatedly produced new regressions,
  and each round's new mechanism is what the next review should look at hardest.
- A pull request merges, squashed, when a review finds no blockers, `make build test lint` passes
  on the head, and both the Linux check (workflow `CI`) and the macOS check (workflow `macOS`)
  succeeded on the head commit. Read `linux / ubuntu-24.04` and `macos / macos-latest`. Each
  appears when the parts of its run have ended (the same name with `, checks`, `, desktop 1` or
  `, desktop 2`) and succeeds only when all of them did. A skipped macOS check is not a pass: it
  is named `macos`. A failed part can be run again alone, which also renews the result.
- Linux runs on every push. macOS does not: once review has found no blockers, the agent that
  will merge adds the `ready-to-merge` label, which starts the macOS run. Each later push to a
  labelled pull request runs macOS again on the new head. The label does not touch the Linux run.
  macOS is only exercised in CI, so read its result.
- Changes to the documents alone go straight to `main`.

## Development

Images are stored in Git LFS. Before packaging the desktop icon, run `git lfs install --local` and
`git lfs pull` in the checkout. Keep the image patterns
in `.gitattributes` and enable LFS in any CI checkout that uses those files.

Run these commands at the repository root on Linux or macOS. Use Git 2.36+, GNU Make,
a C/C++ toolchain, rustup and Node 22.12+ with npm. `rust-toolchain.toml` pins Rust 1.95.0
with rustfmt and Clippy. Make installs the locked client dependencies and rebuilds changed
assets before Cargo embeds them. Cargo fetches the Go grammar from github.com at its pinned
commit, and the other crates from crates.io.
Run `make client` before using Cargo or rust-analyzer directly, including after client edits.

| Command | Result |
| --- | --- |
| `make build` | Builds the release workspace. `target/release/rvw` includes the browser client. |
| `make test` | Runs the client and Rust workspace tests, including a CLI smoke test with a temporary home and empty PATH. |
| `make lint` | Checks Rust formatting, Clippy, client formatting, Biome lints, TypeScript types, parser support statuses and document length. Warnings fail the checks. |
| `make parser-counts` | Prints how many parser support entries have each status, per page and in total. |
| `make notices` | Generates `THIRD-PARTY-NOTICES.txt` with Rust, native library, grammar, query, JavaScript and runtime notices. |
| `make desktop-install` | Installs the packaged Electron app and a relative command link under `PREFIX`. Use a temporary prefix during development. |
| `make desktop-test` | Tests packaging, browser and desktop workflows in temporary profiles. `PART=1` or `PART=2` runs one part alone. |
| `make demo` | Films the app with the story in `desktop/demo/story.mjs` for the README, in about 3 minutes. Needs Chrome and ffmpeg with libx264. `REHEARSE=1` only goes through the story, as the daily macOS run does. Make it again when a change shows in the film, before a release at the latest. |
| `make acceptance` | Builds a temporary installation, exercises the issue #1 workflow from a fresh home and checks the measurement report. |

CI runs build, test, lint, notices, desktop tests and acceptance on Linux for every pull request
push and every push to `main`. The two parts of the desktop tests run at the same time as
everything else, each in a job of its own. `desktop/parts.mjs` lists the phases of each part,
and a new phase is added there. A newer push to a pull request cancels its run in progress. The
same checks run on macOS once a day against `main`, on a pull request labelled `ready-to-merge`,
and on request (`gh workflow run macos.yml --ref <branch>`). A run reports on the branch it was
started from, so one started from `main` with `-f ref=<branch>` checks that branch but leaves
its result on `main`. A failing daily run opens or comments on an issue assigned to the owner.
Keep the Cargo, client and desktop lockfiles in version control. The desktop tests use
Chrome and Electron. Linux needs Xvfb, xauth, xprop and working Chromium sandbox support.
The acceptance script runs `make desktop-install` itself and limits the application's
runtime PATH to the test directory containing Git and the fake openers, plus the installed
command directory. It checks the report without rerunning the benchmarks.

Use only the isolated environment described above. With `RVW_PORT=0`, the daemon binds
an OS-assigned port. Use the origin it reports. A saved `server.port` takes precedence
at startup. `target/release/rvw serve` runs in the foreground. Commands start a daemon
on demand and reuse the running daemon's origin. The data directory selects the daemon.
A newer build can replace it, as can a different executable with the same version.
`target/release/rvw stop` stops it. Detached stderr goes to `daemon.log` in the data
directory (1 MiB limit).

A GET never changes state. Keep all HTTP routes behind the shared loopback request checks.

The Cargo workspace is rooted here. `crates/rvw` owns command dispatch, per-user files and
daemon startup. `crates/server` owns the loopback HTTP service and embeds `client/dist`.
`crates/core` (`rvw-core`) is for the review model and store, `crates/git` for repository reads and
snapshots, and `crates/intelligence` for parsing and navigation. The TypeScript and SolidJS
client starts at `client/src/index.tsx`. The code renderer is in `client/src/viewer/`.
`desktop/` holds the Electron shell and end-to-end tests. For client-only work, `npm --prefix client run dev`
starts Vite after the first build.

## Writing the documents

The documents twice grew until people could not read them, mostly through these habits:

- a paragraph added for each fix round;
- an edge case from review recorded as prose instead of as a test or navigation fixture;
- mechanism, constants and algorithm steps restated from the code;
- one language's behaviour on a general page (it is a row on that language's support page);
- the same fact stated in several documents;
- history and superseded text left in place. Git keeps it.

Leave a sentence out if a reader could get it from the code or a test, or when unsure. Most pull
requests change no document, and a fix round changes no guide. A new feature gets a line or two that a
person would look for. How it behaves in a particular case belongs in the setting's description, the
app's own text or a test. A requirement, decision, budget or measurement is updated where it stands.

A decision records what was decided, its status, the reason, what would change it, and the
alternatives considered, each with a short reason where there is one. A measurement records the
budget, the latest number, its date and commit. `make lint` runs `scripts/check-docs.mjs`: a page has
at most 250 lines and 20,000 bytes. Make room by removing text, not by a new page.

## The design

- Technology choices are proposals until `docs/decisions/README.md` marks them accepted. A
  measurement is what changes one.
- This repository is public, at `github.com/JosephWest2/review_master`, under the Apache License 2.0.
  Work is planned and tracked in its GitHub issues.
- Diagrams are Mermaid blocks inside the markdown. Use only `flowchart`, `sequenceDiagram`,
  `stateDiagram-v2` and `erDiagram`, and check every block renders before committing:
  `scripts/check-diagrams`.
- State each fact in one document and link to it from others. When a change alters a requirement
  or a decision, update the document that states it.
- The unit is a snapshot of the code, and a comparison is optional. Nothing in the viewer, the
  index or the assistant may assume a diff exists. See D13 in `docs/decisions/README.md`.
- The answers a review offers are set by its submission. Do not build anything around a fixed
  pair such as accept and reject, or around a verdict on each file. See D18 in
  `docs/decisions/README.md`.
- Keep the existing boundary between the review store and Git when it helps with code reviews.
  Design new interfaces around actual code review and exploration needs. See D34 in
  `docs/decisions/README.md`.
- Everything works with no configuration. A change that adds a required setting, a required
  install or a first-run question needs a default that removes it. See
  `docs/requirements.md#out-of-the-box`.
- MCP and the `rvw` command line are both first-class interfaces for agents. The command line
  offers every operation. MCP offers the ones an agent uses during a session. Do not describe an
  agent operation as available through MCP only, and list any new operation in the table in
  `docs/agents.md` that says which are where.
- Keep mechanism and behaviour apart. Mechanisms (tools, events, the stored model) are fixed and
  few. What agents are told, what answers a review offers and what the defaults are belong in
  configuration, where a person can change them. See D19 in `docs/decisions/README.md`.
- Every setting is declared in the settings registry, so that it can be found and changed by an
  agent. Do not design a behaviour that is tunable only through the UI or only through a file. See
  D12 in `docs/decisions/README.md`.
- Anything written for agents to read or call (tool descriptions, guidelines, errors, prompts,
  schemas) assumes capable, trustworthy agents. State the goal and the reason, and leave the
  method to the agent. Add a rule only for a problem seen repeatedly, and prefer removing rules
  to adding them. See D17 in `docs/decisions/README.md`.
- Describe behaviour the way an application has it, not the way a legal document words it. "The
  assistant is off until you set up a connection" is the style. Consent dialogs, confirmations
  on settings and lists of things the program promises not to do are not. Settings are changed
  freely by the person and by agents, with no confirmation step (D12).
- Performance budgets in `docs/budgets.md` are requirements. A change that affects one needs a
  measurement.
