# Architecture decisions

Each entry gives the question, the options, a recommendation and what would change it. An entry
is **proposed** until the owner agrees, when it becomes **accepted** and the date is recorded
here. The table gives the state of each. References to spikes record the original study
plans. The MVP went straight to implementation. The [measurement report](measurements.md)
describes the tests that ran and the limits of their results.

| # | Decision | Status |
| --- | --- | --- |
| D1 | Application shell | Accepted 2026-12-12: Electron around the web client, in the MVP (details of the shell proposed) |
| D2 | Code viewer | Accepted 2026-12-12: the custom renderer |
| D3 | Navigation without a language server | Proposed |
| D4 | Enforcing a blocking review | Proposed |
| D5 | One Rust daemon | Proposed |
| D6 | Feedback delivery | Proposed |
| D7 | Where highlighting happens | Proposed |
| D8 | Plugin mechanism | Set aside by D34 |
| D9 | Git library | Proposed |
| D10 | Assistant runtime | Both ways to connect confirmed by the owner 2026-12-11. Per-client checks open |
| D11 | Voice providers | Proposed |
| D12 | Settings | Accepted 2026-12-11 (one point open) |
| D13 | A diff is a layer | Accepted 2026-12-11 (the selector's form is proposed) |
| D14 | Changing code from inside Review Master | Under consideration |
| D15 | Pointing, not a cursor | Working design, from the owner 2026-12-11 (additions proposed) |
| D16 | Who answers a question | Settled 2026-12-11: a built-in assistant is a requirement, and the tools are open to any agent. Routing of `q` proposed |
| D17 | Agent-facing guidance assumes capable agents | Accepted 2026-12-11 |
| D18 | The submission sets the response options | Working design, from the owner 2026-12-11 (additions proposed) |
| D19 | Mechanism in the core, behaviour in configuration | Working design, from the owner 2026-12-11 (additions proposed) |
| D20 | The viewer's tools are open to any agent | Working design, from the owner 2026-12-11 (additions proposed) |
| D21 | A queue and a history, and status that does not follow git | Queue and history from the owner 2026-12-11. The rest proposed |
| D22 | Exploring and reviewing are one system | Proposed. The question is the owner's, 2026-12-11 |
| D23 | Changes from the outside review of 2026-12-11 | Proposed |
| D24 | Solid code, a plain header and a curated reading list | From the owner 2026-12-11. Two placements still open |
| D25 | One list of everything, and plain comment and question boxes | Plain comments accepted 2026-12-12. The launcher is the working reference |
| D26 | A right panel that can be put away | From the owner 2026-12-11. What goes where is still open |
| D27 | Questions are answered where they are asked | From the owner 2026-12-11. The second key is proposed |
| D28 | Model, effort and selectors are set in the assistant panel | From the owner 2026-12-11. Setting names proposed |
| D29 | A compact comparison control that agents can set | From the owner 2026-12-11. Two separate pickers |
| D30 | Four file filters in the explorer | From the owner 2026-12-11. Details proposed |
| D31 | A pull request can be reviewed, and its description is the summary | From the owner 2026-12-11. Planned after the MVP |
| D32 | The sections of a reading list are free-form | Accepted 2026-12-12 for the MVP |
| D33 | An item the owner added is the owner's | Proposed 2026-12-12 |
| D34 | Project scope | Accepted 2026-12-12 for now. Code review and code exploration |
| D35 | Documentation beside the code | Accepted 2026-12-12 |

## D1: Application shell

**Question.** What does the UI run in?

| Option | For | Against |
| --- | --- | --- |
| **Web client served by the daemon**, opened in a browser tab or an app-mode window | Nothing to package. The same client runs in a local browser. Fast to build and to change. | No native menus or global shortcuts. Some keys belong to the browser unless it runs in an app-mode window. |
| **Electron** | The same engine everywhere, so one set of performance numbers. Full control of the window and keys. | Largest install and memory. A second runtime (Node) to keep secure and updated. |
| **Tauri** | Small. The host process is Rust. | Uses the system webview. On Linux that is WebKitGTK, which is slower than Chromium and has driver-specific rendering problems. Behaviour differs per platform. |
| **Native Rust GUI** (GPUI or similar) | Best frame times and memory. One language. | The code viewer, text selection, comment UI and accessibility are all built by hand. Pre-1.0 frameworks. No access from another machine. |

**Decision (the owner, 2026-12-12).** Electron, with the web client inside it, and it is part of
the MVP. The daemon still serves the web client, and the shell is a thin window around it, so the
same client also opens in a paired browser on the machine running the daemon. A second
machine would need a separate way to reach it.

**Why not a browser window.** The owner's reasons, from daily use of web apps in app-mode windows:

- An app-mode window belongs to the browser. Closing the browser closes it, so it is not an
  application of its own.
- It is hard to find with the window switcher, because it is one more browser window.
- Review Master is not a tabbed application. It has a launcher, and one window.

Parts of this can be worked around without a shell (a separate browser profile and window class
give a separate process and, on Linux, a separate entry in the switcher), but not on macOS, and a
page can never bring an existing window to the front. The list below was the known cost of a
browser tab, and it is what the shell now removes:

- A link clicked in a chat window opens a new tab each time. The shell routes every link into its
  one window and brings it forward.
- The browser keeps some keys for itself. The shell has all of them.
- The operating system's speech recognition can only be reached from a native process (see D11).
- Desktop notifications from a tab need the tab to be open.

**What Electron costs, and why that is accepted.** The runtime is bundled, so nothing is installed
beside the application. The cost falls on the project and not on the person installing: each
release carries its own Chromium and Node, so the download is large and memory use is higher than a
tab; Chromium's security fixes reach people only through a new release; and each platform needs
packaging, with signing and notarisation on macOS for anything distributed.

**The shell.** See [desktop pairing and handoff](zero-setup.md#desktop-window).

- It has no UI of its own. It loads the web client from the daemon, and nothing in the client
  depends on it, so everything also works in a browser.
- It starts the daemon when none is running, and pairs itself as the owner without a browser
  being involved.
- One window. A review link from a paired browser, `rvw open` and `rvw .` go to that window and bring it forward. A
  second start of the application does the same and exits.
- The page runs sandboxed, with context isolation and no Node integration. The window only ever
  shows the daemon's origin. HTTP and HTTPS links to other origins open in the system browser.
- The `rvw` binary ships inside the application.
- For the MVP it is built and run locally on Linux and macOS. Signed installers and updates are
  later work.

**What would change it.** If the client inside Electron misses the scroll, open and cold-link
budgets in [overview.md](overview.md#performance-budgets), the native option is reconsidered.

**State of the alternatives, at the time of writing.** Tauri's Chromium-based runtime, which would
remove its main drawback on Linux, exists only as an alpha in its next major version. GPUI is still
before 1.0 and has begun to list a browser target. Neither was rechecked when this was decided.

## D2: Code viewer

**Question.** How is the diff and code view built?

| Option | For | Against |
| --- | --- | --- |
| **Custom virtualized read-only renderer** over rows from the daemon | Exactly the model needed: precomputed tokens, removed lines as real text, comment rows, one row model for unified and split. Small. | Selection and copy across rows that are not rendered, find-in-file and screen-reader support have to be built. |
| **CodeMirror 6**, read-only, holding one document with removed lines interleaved as real text | Mature viewport virtualization with variable line heights, selection, search and accessibility. Daemon tokens and diff colours apply as decorations. Removed lines stay navigable. | Line numbers for two sides, and split view, have to be built on top. More code than is used. Its merge add-on is not usable here, because it shows removed text as widgets. |
| **An existing diff component** (for example `@pierre/diffs`) | Diff layouts, highlighting and virtualization already built. | Highlights in the client with its own engine, so the daemon's tokens and symbols are not what is drawn. Whole-file view, navigation hooks and comment rows may not fit. Needs evaluation. |
| **Monaco** | The VS Code editor, with a diff editor. | Large, built for editing, hard to restyle. The opposite of the goal. |

**Decision (the owner, 2026-12-12).** The custom renderer, without building the CodeMirror variant
to compare it with. The design moved towards it after this entry was first written: there is no
text cursor ([D15](#d15-pointing-not-a-cursor)), the code stays solid with boxes floating over it
([D24](#d24-solid-code-a-plain-header-and-a-curated-reading-list)), tokens and rows come from the
daemon in pages, and unified and split view share one row model. An editor core wants the whole
document in the client and brings a cursor model that is not used.

The daemon compares words on the lines paired by the split view. It sends the same
column ranges in both layouts. A page can then show exactly what changed even when
the other side of an edit is on a different page.

**What it has to build that an editor core gives for free.** Selection and copy across rows that
are not rendered, search in the file, wrapped lines, and use with a screen reader and with the
keyboard alone. It also has to map the pointer to a token and a line, on every kind of row, in the
time of a frame. These are acceptance items for the web client, not things to find out later.

**What would change it.** If the renderer cannot meet the scroll and pointer budgets with all of
the above built, read-only CodeMirror 6 holding one document with removed lines interleaved is the
fallback.

**The framework** is SolidJS (the owner, 2026-12-12). It is the lowest-stakes of the three choices,
because the code viewer does not depend on it.

## D3: Navigation without a language server

**Question.** How does go-to-definition work on any snapshot, with no checkout and no build?

**Recommendation.** Three tiers, described in
[code-intelligence.md](code-intelligence.md#go-to-definition-in-tiers): a parser-based tier that is
always on, an optional precise index (SCIP), and an optional live language server. When the parser
tier is unsure, it shows a ranked list.

The precise index should not need a command where the means for it already exist. An index file
already in the project is used automatically. Where a language tool and a built project are already
on the machine, building an index is offered in one click, because it can be slow and can run the
project's code. See [code-intelligence.md](code-intelligence.md#using-what-is-already-there).

**Why not only a language server.** It needs a checkout and usually a build, takes time to warm up,
covers one snapshot, and may run code from the change under review.

**Why not only the parser.** It has no types, so some lookups are ambiguous. A tool that sometimes
jumps to the wrong place without saying so would not be trusted.

**What would change it.** The [MVP measurements](measurements.md#navigation) cover
hand-checked examples in ten languages. The sample is too small for a first-class claim.
A larger comparison with a language server on real diffs could justify recommending an
attached index for a language that misses the bar.

## D4: Enforcing a blocking review

**Question.** The agent waits for the reader's answer on a blocking review.
How can a local hook check for the answer its workflow expects when the
[submission sets the choices](#d18-the-submission-sets-the-response-options)?

| Option | For | Against |
| --- | --- | --- |
| **The agent waits** because the tool tells it to | No setup. Works everywhere. | Depends on the agent following instructions. |
| **`rvw gate`** in a local git hook | A real check: the push or merge fails. Local. | Each repository has to install the hook. Hooks can be skipped. It cannot run in hosted CI. |
| **A status on the hosting service** | Enforced where merges happen, with branch protection. | Ties a local tool to a service and to credentials. |

**Recommendation.** The first two. The tool descriptions tell agents to wait, and `rvw gate` gives
repositories that want a hard stop a way to have one. Leave the hosting integration until there is a
need for it.

**What the gate checks.** The caller names the review, revision and expected
option. For example, a release script can run
`rvw gate HEAD --review rv_7 --revision 2 --option ship`. Exit 0 requires both
conditions below.

- The named review belongs to this repository. Revision 2 is still latest,
  its eligible head tree matches the commit, the delivered answer is `ship`
  and the review has not been withdrawn. Closure preserves an answer.
- No blocking review whose latest revision covers that same tree is pending.

A response in its undo window counts as pending. A new revision makes the old
answer ineligible even if its tree is identical. The tree comparison allows a
rebase or squash that preserves the files. A commit made after reviewing a
working copy must contain the exact snapshot. If a snapshot was incomplete,
commit the work and submit the commit as a new revision. A pre-push hook checks
the pushed tip.

**Why the caller names the choice.** A choice between two implementations can
mean “start from this one and send me a revision.” Each review defines its own
options. Even `ship` can mean different things on two reviews. A caller supplies
the answer it expects instead of asking the reader to group every choice into
one of two verdicts. The gate compares ids and never interprets labels. An agent
can record a reader's answer. The response records which session acted.

**Where it runs.** The gate asks the local daemon, so it works in a local git hook. `pre-push` is
the dependable place: it sees every commit that leaves the machine. A `pre-merge-commit` hook
covers less than its name suggests. Git does not run it for a fast-forward merge, which makes no
merge commit, or for a merge whose conflicts were resolved by hand. The documents say which
operations a hook protects, and do not claim that merges are covered. It does not work in hosted CI, which cannot reach
the daemon. For that, an approval would have to be exported as a signed record that CI can verify,
which is left for later along with the hosting integration.

**What it protects against.** Slips by agents that are capable and cooperative: merging the wrong
commit, or adding a change after approval. It is an optional check that a repository can turn on,
not a constraint on every agent ([D17](#d17-agent-facing-guidance-assumes-capable-agents)). It does not protect against an agent that
sets out to cheat. An agent can record an approval, including on a review it submitted.
The gate assumes that agent accurately records the reader's instruction. Independent
enforcement would need a boundary outside the machine.

## D5: One Rust daemon

**Question.** How is the backend structured?

**Recommendation.** One long-running Rust process per user that holds all state and serves MCP, the
HTTP API and the web client. The CLI and the MCP stdio shim are the same binary talking to it.

**Why one process.** Several agents and several windows share the same reviews, caches and event
log. A single owner of the SQLite database and the caches avoids coordination.

**Why Rust.** The hot paths (parsing, diffing, indexing thousands of files in parallel) benefit from
it directly. gitoxide and tree-sitter are native to it. One static binary is easy to install.

**Alternative.** A Node or Bun server with native addons. Faster to start writing, but it puts the
hot paths behind a foreign-function boundary and adds a runtime to install.

## D6: Feedback delivery

**Question.** How do your decisions reach the agent?

**Recommendation.** An append-only event log. Agents long-poll it with a cursor through one tool,
`wait_for_feedback`. A callback URL is added later for orchestrators.

**Why long polling and not push.** An agent in a session can only act on something when a tool call
returns. Server-initiated MCP messages are not handled the same way across clients. A tool call that
waits is the one mechanism every client supports, and for the agent it behaves like push: it returns
the moment something happens.

**What it costs.** While a human takes hours, an agent that loops on the wait takes a model turn
each time the wait runs out. The cost depends on the wait length, which depends on the client, the
transport and the version, and the sources do not agree. As reported by an outside review on
2026-12-11, and not checked again here: Claude Code's documentation gives 60 seconds for an HTTP
server to begin its response, and an idle limit of 30 minutes for stdio and five minutes for
network transports. Codex CLI 0.177.3 sets 300 seconds in its source, while its published guide
says 60. The MVP uses stdio and limits a wait with `server.wait_ms` (45 seconds by
default). [The waiting protocol](mcp-api.md#what-waiting-costs) describes retries.

**Alternatives to measure.** A background `rvw wait` command that exits when there is feedback, for
clients with background tasks. The tasks extension in newer MCP revisions, where clients support it.
Either could become the default for long waits.

Before choosing different defaults per client and transport, measure tokens per hour of
waiting and time to deliver feedback on each.

## D7: Where highlighting happens

**Question.** Is syntax highlighted in the daemon or in the client?

**Recommendation.** In the daemon, with tree-sitter, cached by blob id.

**Why.** Navigation already needs a parse of every file. Using the same parse for highlighting means
one parser, one set of grammars and one cache, and the client stays small. Native parsing is faster
than parsing in the browser, and the result is reused across reviews.

**Against.** Tokens have to be sent to the client, and highlighting quality depends on the
tree-sitter queries for each language, which vary.

**Alternative.** A client-side highlighter such as Shiki, with TextMate grammars. Often better
looking out of the box, but a second parser and a larger client.

**Markdown follows the same rule.** It is parsed in the daemon and the client draws the blocks it
is sent ([code-intelligence.md](code-intelligence.md#markdown)). A Mermaid fence keeps
its source in the event stream. When a diagram comes into view, the client loads the
bundled drawing library in a sandboxed frame. The frame measures labels locally and
passes back an image. This keeps diagram layout out of both the daemon and startup.

## D8: Plugin mechanism

**Set aside by [D34](#d34-project-scope).** The earlier proposal would have let manifests
and custom renderers add review types. It has no implementation milestone. The existing
interface between the store and code snapshots is described in [extensibility.md](extensibility.md).

## D9: Git library

**Question.** How does the daemon read repositories?

| Option | For | Against |
| --- | --- | --- |
| **gitoxide (`gix`)** | Pure Rust, fast, and usable from many threads through its thread-safe form of a repository (the ordinary handle is not shared between threads). Tree diff with rename tracking and blob diff are built in. | Some features are still incomplete, so a fallback is needed. |
| **libgit2 (`git2`)** | Complete and well known. | A C dependency. Its repository handle is awkward to share across threads. |
| **The `git` binary** | Always correct, always complete. | A process per operation is too slow for per-file reads. |

**Recommendation.** gitoxide for all reads, with the `git` binary as the fallback for anything it
lacks. The daemon's writes (refs under `refs/review-master/`, and the snapshot commit for
uncommitted work) can use either.

**Known gaps, at the time of writing.** gitoxide implements what the common path needs: object
reads, tree diff with rename tracking, blob diff, merge base. Its own status page lists three cases
it does not cover, and each gets a defined behaviour:

| Case | Behaviour |
| --- | --- |
| A repository using the reftable ref format | Fall back to the `git` binary for ref resolution |
| A partial clone, where objects are fetched on demand | Refuse with a message if an object is missing. The daemon never fetches, because a fetch runs external programs. |
| A SHA-256 repository | Test before deciding. Recent versions have a `sha256` feature, as reported by an outside review on 2026-12-11. Refuse with a clear message if it does not hold up. |

**The fallback is hardened.** The `git` binary can run programs named in a repository's
configuration (hooks, filters, pagers, external diff tools). When the daemon calls it, it does so
with those turned off: no hooks, no filters, no external diff or text conversion, no pager, no
prompts, no fetching of objects that are missing, and system and global configuration ignored
where they could name a program.

**As built, 2026-12-12.** The hardened Git binary resolves revisions and merge bases,
reads raw objects, index entries, attributes and ignore rules, and updates pin refs.
This lets the reader stop a stalled operation even during pack decompression. Gitoxide
decodes commits and trees, hashes and encodes objects, and computes histogram diffs.
A working revision pins the existing checkout commit and reuses its blobs. The daemon
stores other captured content and the manifest outside the repository. It creates no commit.

## D10: Assistant runtime

**Question.** The built-in assistant is a model with tools. What runs the loop, and where do the
credentials come from?

| Option | For | Against |
| --- | --- | --- |
| **A small loop in the daemon**, written against provider APIs behind one interface | In-process access to the index, so tool calls cost microseconds. Full control of streaming. Any provider with an API key, and local models. No extra runtime. | Needs an API key, which many people do not have or do not want to set up. Tool-use loops, streaming and prompt caching are maintained here, once per provider API. |
| **A coding agent's own client** (Claude Code, Codex, Antigravity), run as a subprocess and given the tools over MCP | No key. Uses the subscription the person already has. The loop, context management and caching already exist. | Slower to start, and more tokens per request. Less control. The client's own tools (file edits, shell) must be reliably switched off. Depends on each agent's terms. |

**Recommendation.** Offer both, and let the person pick. Neither is used until they do. The owner
confirmed this on 2026-12-11, when the built-in assistant became a requirement
([D16](#d16-who-answers-a-question)): it connects by wrapping a coding agent's client or with an
API key.

The tools are defined once and served by the daemon, so the two options share almost everything:
the read tools, the handles, the location check and the viewer tools. They differ only in what runs
the conversation. Serving the tools over MCP is also the mechanism that would let an outside coding
agent drive the viewer, so the second option does not add a separate design.

**No connection is used silently.** An earlier draft had the daemon find a key in the environment
and start using it. The owner's concern was that a key on someone's machine was not put there for
this. So the assistant is off until a connection is set up: the chat panel lists what is
available and you pick one, or the setting is changed like any other ([D12](#d12-settings)). To
build the list, Review Master checks only whether `ANTHROPIC_API_KEY` or `OPENAI_API_KEY` is set,
whether the named agent commands are installed, and whether a local model server answers. See
[zero-setup.md](zero-setup.md#connecting-the-assistant).

**To confirm, for each coding agent, before its option ships.**

- **Terms.** Whether another tool may run the agent's client on the person's own login. At the time
  of writing, Anthropic's page on this allows a product to offer Claude Code under conditions:
  the client is unmodified, its ways of signing in are not restricted, and each person uses their
  own credentials. Running the person's own installed client meets the first and the third. The
  second needs a careful reading, because the lock-down removes provider keys from the client's
  environment. These pages change, so the terms are read again for each agent before its option
  ships. If the answer is no for one of them, that agent is not offered.
- **Lock-down.** That the client passes every point of the list in
  [assistant.md](assistant.md#through-a-coding-agents-client): built-in tools off, no user
  configuration loaded, an empty directory, no provider keys in its environment, no stray
  session file, and a credential of its own.
- **Cost.** The added time to the first visible action and the tokens per request, measured.

**What was found, 2026-12-11.** An outside review looked at the three clients installed on the
owner's machine and at each vendor's published pages. The versions, and that the options named
exist, were checked again here from each client's `--help`. What the pages say is as that review
reported it and was not read again here. None of it shows that a client is isolated: that takes
the test in [spike 3](roadmap.md#spike-3-mcp-client-behaviour).

| Client | Options that exist | What is missing or unclear | Terms, as reported |
| --- | --- | --- | --- |
| Claude Code 2.1.346 | `--tools ""`, `--strict-mcp-config`, `--mcp-config`, `--no-session-persistence`, `--safe-mode`, `--restricted`, `--disable-slash-commands` | `--bare` does not use the subscription login. Safe mode may keep behaviour set by an administrator. With MCP tools present, one built-in tool for ending the conversation remains. | A product may offer it if the client is unmodified, its ways of signing in are not restricted, each person uses their own credentials and is billed directly, commercial terms are agreed, and the branding rules are kept. Running the official program is treated differently from standing between a person and their subscription. |
| Codex CLI 0.177.3 | `codex exec` with `--json`, `--ephemeral`, `--skip-git-repo-check`, `--ignore-user-config`, `--ignore-rules` | No single option turns off every built-in tool. The shell tool and web search can be turned off by settings, and a read-only sandbox still runs commands. The options above do not show that global instructions and skills are left out. | OpenAI documents embedding Codex in another product through its app server, which is worth weighing against `exec` for a conversation that continues. |
| Antigravity (`agy`) 1.5.26 | `-p`, `--settings`, `--agent`, `--disable-slash-commands`, `--sandbox`, structured output, and custom agents with a list of allowed tools | No documented option leaves out all of the user's configuration. Headless mode can run actions without asking. | Google's FAQ allows the unmodified client through its supported interfaces, a headless command line and another product's interface included. It forbids using it as a plain route to the model and pooling people's entitlements. |

Two points bear on billing. With `ANTHROPIC_API_KEY` in its environment, `claude -p` uses that key
and bills the API. Signed in with a plan, it draws on the plan's limits. Removing the one variable
does not by itself make sure the plan is what gets used.

**Open, and the owner's to decide.** The lock-down removes provider keys from the client's
environment. Claude Code's terms, as reported, say its ways of signing in must not be restricted.
Whether those two can both hold is not settled, and it decides whether that connection is offered.

**What would change it.** If no agent's client passes the three checks, the second option is
dropped and the choice is a key or a local model. If the second option turns out to be fast enough
and is what people pick, the daemon's own loop may not be worth maintaining for more than one
provider API.

## D11: Voice providers

**Question.** Dictation needs speech recognition. Which provider is the default on each platform?

| Option | For | Against |
| --- | --- | --- |
| **The operating system's on-device recognition** | No download. Private. Usually fast. | Not every platform has one. Reaching it needs a native process with microphone permission, which a browser tab does not have. |
| **A local model run by the daemon** | Works everywhere. Private. | A download on first use. Speed and accuracy depend on the machine and the model size. |
| **A cloud transcription API** | Usually the most accurate, on any machine. | Needs a key. Audio leaves the machine. |
| **The browser's built-in recognition** | Zero setup where it exists. Some browsers now offer an on-device mode, which would make it a private, zero-download default. | Missing in some browsers. Some implementations send audio to a server. |

**Recommendation.** A provider interface in the daemon, with the default chosen per platform as the
best option that keeps audio on the machine: the operating system's where it is good, the local
model elsewhere. A cloud provider is used only when selected. All of it is configurable.

**To confirm.** A measurement on each platform of latency, accuracy on review speech (which is full
of identifiers), and model size, to fix the defaults. Which browsers offer on-device recognition.
Whether the operating system's recogniser can be reached from the daemon, or only from a packaged
shell, which would add weight to choosing a shell in D1.

## D12: Settings

**Status.** Accepted by the owner on 2026-12-11.

**Question.** Every setting should be easy for an agent to change, so that behaviour is adjusted in
conversation. The agents that change settings are also the agents being reviewed. Should some
settings need the owner's confirmation?

**Decision.** No. One registry of settings in the daemon, from which the CLI, two MCP tools, the
settings page and the reference are generated. An agent can change any setting, and every change
applies at once. Details are in [configuration.md](configuration.md).

**Why a registry.** If settings are read ad hoc from a file, some end up reachable only from the UI
and others only from the file, and an agent has no way to discover them. Declaring each one once,
with a description written for a model to match against, is what makes "ask for it" work for every
setting and not only the common ones.

**Why no confirmation step.** A design with a guarded class, where changes to the gate, the rubric,
review policy and providers waited for one click, was proposed and rejected by the owner as
unnecessary. The point of this pillar is that you ask and it is done. The owner's comparison is an editor
asking for consent before its own settings change: it makes no sense, because anyone with access
to the file system can change the settings file, so a confirmation in one interface protects
nothing. Agents are assumed to be
cooperative, which is the same assumption the rest of the tool makes
([D4](#d4-enforcing-a-blocking-review)).

**What is kept instead.** Visibility, not permission: every change raises a notice with who made it
and an undo, every change is logged, and a review records the policy and rubric it was submitted
under. Keys can be set by an agent but are never returned by any path.

**Reader appearance.** Use Commit Mono with its ligatures and arrows enabled and
the One Dark palette by default. Bundle the named code fonts for offline reading.
The font, ligatures and color scheme are user preferences in the same registry,
so they follow the reader across repositories and open windows.

**Review settings.** [Settings](ui.md#settings) in the review header shows the rubric and
policy saved with the selected revision. This record is read-only so you can check the rules
behind an earlier answer even after someone changes the defaults. The general settings editor is
planned separately.

**What would change it.** An agent being seen to loosen review rules in order to get its own work
through. The remedy would be a confirmation on those specific settings.

**Model connections** ([D10](#d10-assistant-runtime)). Settled by the owner on 2026-12-11. The
assistant is off until a connection is set up, and Review Master does not pick up a key or a
login and start using it by itself. That is ordinary application behaviour, like a program that
shows a field for a key on first run. It is not a consent step, and there is no dialog asking
for agreement. The connection is a setting, so an agent can set it like any other. The owner's
words: this is an application, not a legal document.

A stricter rule, where only the person could make the first use of a key found on the machine,
was written in after a review and removed by the owner the same day. One fact stays fixed
whoever makes a change: a stored key belongs to the address it was entered for and is never sent
to another.

**Open: the built-in assistant and the few settings that run code or send data.** Raised in
review, and the owner's to decide. The built-in assistant reads text from repositories, which
may be written to mislead it, and it is otherwise unable to affect the machine. Settings are its
one way to do so: a file could talk it into turning on automatic index builds, which run code
from the project, or into pointing a provider at another address. A coding agent is a different
case, since it already runs commands as you and a setting gives it nothing new.

| Option | Effect |
| --- | --- |
| **Leave it.** The assistant changes any setting, like every other caller. | Simplest, and what this decision says today. The notice and the undo are the only defence. |
| **Narrow the assistant only.** For the handful of settings that run repository code or add a destination, the assistant shows the change for one click. Everything else it applies at once. Coding agents are unaffected. | Closes the path. It is not the guarded class rejected above: it applies to one caller and to four or five settings. |

The recommendation is the second. The built-in assistant is now a requirement
([D16](#d16-who-answers-a-question)), so this does not go away by itself.

## D13: A diff is a layer

**Status.** The principle was set by the owner on 2026-12-11. The form of the control is proposed.

**Question.** The first use is reviewing the difference between two commits. Should the
architecture be built around a pair of commits?

**Decision.** No. The unit is a **snapshot**: one commit, or a working tree. A comparison with a
second snapshot is optional and adds a diff as a layer. There is one viewer, with no separate diff
and non-diff modes. A review is a pinned snapshot and comparison with a reading list on top. See
[code-intelligence.md](code-intelligence.md#snapshots-and-comparisons).

**Why.** Exploring a code base matters as much as reviewing a change, and people move between the
two constantly: from a changed line to the unchanged function it calls, from a review to the code
around it. Two modes would mean two sets of behaviour to learn and to build. It also costs nothing
technically: highlighting, navigation, search and the assistant only ever needed a snapshot, and a
file with no comparison is a file whose rows are all unchanged.

**What it rules out.** Any component that needs a base to work. The index, the row model, the
explorer and the assistant's tools all take a snapshot and
an optional comparison.

**Proposed form.** Two selectors in the viewer's header, *at* and *compared with*, where *compared
with* can be nothing. One key turns the comparison off and on. See
[ui.md](ui.md#one-viewer-with-or-without-a-diff). The owner has said this form is not fixed.

**Left open.** Whether comments made while exploring, outside any review, should be collected
somewhere agents can pick them up. It would let you start the conversation, not only answer it.

## D14: Changing code from inside Review Master

**Status.** Under consideration. Raised by the owner on 2026-12-11 as a possibility, not a
requirement. Review and exploration have priority.

**Question.** Review Master can run a coding agent's client ([D10](#d10-assistant-runtime)). A
client run with its own tools on can change files. Should you be able to ask for a code change from
inside the viewer?

**The case for.** The premise of the tool is that you read and agents write. If the best place to
read a change is also where you can ask for the next one, the loop of read, ask, read again never
leaves the viewer. Small requests made from a selection ("make this a class") are awkward to
describe in a terminal and natural to make from the code.

**The case against, or for waiting.** It is a different kind of feature from everything else here:
the rest of Review Master cannot change your code and this can. It brings permissions, collisions
with agents already working in the tree, and the pull towards becoming an agent front end, which
other tools already are.

**The shape it would take.** A separate role, the worker, distinct from the read-only assistant.
The result of every request comes back as a diff in the same viewer. See
[assistant.md](assistant.md#under-consideration-asking-an-agent-to-change-code).

**What is done now.** Only what keeps it possible: the code that runs an agent's client is a
general session with stated permissions, and nothing else assumes that no agent started from here
can ever write.

**What would decide it.** Using the review and exploration loop for real, and seeing how often the
next step after reading is a small change request, and how awkward it is to make it elsewhere.

## D15: Pointing, not a cursor

**Status.** Proposed by the owner on 2026-12-11 and adopted as the working design. The parts added
while writing it down are marked as proposed below.

**Question.** How do you say which piece of code an action is about?

**Decision.** With the mouse pointer. The viewer has no text cursor. Whatever is under the pointer
is the target, a selection overrides it, and single keys act on it. See
[ui.md](ui.md#pointing-not-a-cursor).

**Why.** A text cursor exists so that text can be typed at it. Nothing is typed into the code here,
so a cursor is only a second pointer that has to be moved to where the eyes and the mouse already
are. Removing it removes the step between seeing something and acting on it.

**What the owner specified.**

- The target follows the pointer as it moves over the code.
- `c` opens a comment at the target. The comment goes to the agent with the review's feedback.
- `q` asks a question at the target, or about a selection. It goes at once to an assistant that has
  its full tool set, so the answer can move the view as well as explain.
- Getting around is by search: text in the file (`Ctrl-f`), text in all files, and file names.
- A list of the symbols in the file, hidden by default, to jump through.
- No Vim mode.

**What was added in writing it down (proposed).**

- Letters for navigation at the target (`g` definition, `Shift-g` implementation, `w` where used,
  `v` peek, `f` fold), chosen to sit under the left hand.
- A jump sets the target until the pointer next moves, so the same keys work with no pointer on the
  code.
- Holding the voice key while pointing asks about the target.
- After a jump has set a target, the arrow keys move it by line and by name. This is a keyboard
  cursor in a limited form, added so that the viewer is usable without a mouse. The owner's view
  was that a cursor is meaningless here, so this one is the first thing to cut if it is not
  wanted.
- `b` returns to the current item, and `p` opens the command palette.
- Inside a blurb, `Enter` sends a question and `Ctrl-Enter` posts a comment.
- An empty question means "explain this".
- Questions asked in place are private to the reader, and can be turned into a comment draft.

**Costs and open points.**

| Point | State |
| --- | --- |
| **Use without a pointer.** A jump or a search sets the target. The arrow keys move it by line and by name. | Implemented. |
| **Screen readers.** The viewer exposes a focusable list and announces the active row. Single-letter keys can conflict with a screen reader in browse mode. | Orca on Linux checked. Other readers and a plain-text mode remain open. |
| **Platform keys.** `Ctrl`-click is the context menu on macOS, `Ctrl-Space` switches input sources or methods on some systems, and some browsers keep `Ctrl-Shift-p`. | Defaults are settled per platform and browser by testing. The palette has a plain letter and a button. |
| **Plain click to follow a name.** Fastest, but it competes with double-click and drag selection and makes accidental jumps. | Open. `Ctrl`-click and `g` by default, plain click as a setting to try. |
| **Touch screens.** There is no hover on a touch screen. | Out of scope. This is a desktop tool. |
| **`c` outside a review.** There is no agent to receive the comment. | Open, with "comments while exploring" in [roadmap.md](roadmap.md#open-questions). |

**What it changes elsewhere.** [D2](#d2-code-viewer) no longer needs a caret and does need fast
hit-testing. The optional Vim mode that was under consideration is dropped. The renderer reports
the code under the pointer as an anchor for comments and questions.

**Vim mode, for the record.** An optional mode for moving a cursor with Vim's motions was first
added as a requirement, then held for consideration, then dropped by the owner on 2026-12-11 along
with the cursor itself.

## D16: Who answers a question

**Status.** Settled by the owner on 2026-12-11, the day it was raised. A built-in assistant is a
requirement, because quick one-off questions about a code base are worth having an answer to
without leaving the window. The tools it uses are open to any agent
([D20](#d20-the-viewers-tools-are-open-to-any-agent)). See "Where it stands" at the end of this
entry. The analysis below is kept as it was written, and its recommendation was not taken.

**Question.** When you ask a question at a piece of code, who answers: a model that Review Master
runs itself, or an agent that is already there? And if agents that are already there can answer,
does Review Master need to run a model at all?

**The owner's observation.** With five agents each waiting on a review, a question about review one
can go to the agent that wrote change one, and you move on to review two while it answers. That
agent already has the context. Asked "why did you do it this way?", it can say why. A separate
model reading the diff can only guess. And no second model has to be connected.

**The two kinds of question.**

| Question | Who can answer it well |
| --- | --- |
| About intent: why this way, what else was tried, is this meant to handle that case | The agent that wrote the change. Nobody else has the reasons. |
| About the code as it is: what does this do, where is this handled, show me how these fit together | Any agent that can read the snapshot. Much of it needs no model: go to definition, where used, search and the symbols list. |

**Options.**

| Option | For | Against |
| --- | --- | --- |
| **A. Built-in model only** (the design as written): `q` goes to a model Review Master runs | Answers in seconds. Works with no agent around. | A provider interface, connections and keys, a tool loop and its safety boundary, all inside Review Master. Guesses at intent. |
| **B. Agents only**: `q` goes to an agent session attached to what you are looking at. In a review that is the submitting agent. When exploring it is a session you attach, or one Review Master starts through an installed coding agent's client. | Review Master runs no model and holds no key. One concept, an attached agent, in place of two. Intent questions get the author's answer. Most of it exists already: threads, `reply_to_thread`, `wait_for_feedback`, and the read and show tools offered over MCP. | Answers take as long as an agent's turn, and only come if the agent is still listening. Each question spends the author's context. The author is not an independent reader of its own work. |
| **C. Both**: the author by default in a review, a built-in model for exploring and for a second opinion | Each question goes to the best answerer. | Everything A costs, plus a choice to explain at every question. |

**Recommendation.** B first, and A only if B proves too slow in use. The parts of A that are
expensive to build and to trust are the provider interface, the keys and the in-daemon loop, and B
needs none of them. The thing B must have that is not yet designed is **attaching**: an agent
session declares that it will answer questions for a snapshot, with no review. Starting such a
session through a coding agent's client is the same mechanism [D10](#d10-assistant-runtime)
already describes.

**What B changes if adopted.**

- `q` and `c` both go to the attached agent. `q` asks for an answer and no change. `c` is feedback
  to act on. The private exchange with a built-in assistant described in
  [ui.md](ui.md#asking-in-place) goes away, and so does the third meaning of "question".
- The header's "agent listening" state becomes important: a question to an agent that has stopped
  listening must say so, and offer to start or resume one.
- The in-daemon model loop, the provider interface and the key handling leave the first release.
- Voice and tours stay. They are tools an attached agent calls.

**Risks to check before deciding.**

- **Time to an answer.** How long from posting a question to the answer appearing, for an agent
  waiting in each client. Added to [spike 3](roadmap.md#spike-3-mcp-client-behaviour). If it is
  tens of seconds, B is fine for questions you leave behind and poor for questions you wait on.
- **Agents that are no longer listening.** A session that has ended cannot answer unless it can be
  resumed. Which clients can resume a session from outside is part of the same spike.
- **An author is not a neutral witness.** Its account of its own reasons is a reconstruction, more
  so after a long session, and it tends to defend its work. For "is this right?" a second agent,
  attached as a reader, is the better answerer. That is still B.
- **A question must not start work.** An agent asked "why this way?" may reply by rewriting the
  code. The agent has the words of the question to go on. Add guidance only if this keeps
  happening
  ([D17](#d17-agent-facing-guidance-assumes-capable-agents)).

**Not yet worked out for B.**

- **It leans on D10's second option.** When exploring, B starts a session through a coding
  agent's client. If no client passes D10's checks, exploring has no answerer unless you attach a
  session yourself.
- **Lock-down.** An agent attached to answer questions about a repository you do not know reads
  untrusted text. Whether a session started for that is locked down as the assistant's client is,
  or runs as a normal agent, is not decided.
- **Moving the view.** Settled by [D20](#d20-the-viewers-tools-are-open-to-any-agent): an agent's
  call acts at once, and the jump history takes you back.
- **A tree that has moved on.** The submitting agent may have changed its working tree since the
  revision you are reading. Its answers have to be about the snapshot under review, so a question
  carries the snapshot, and an answer's locations are checked against it like any others.
- **The roadmap.** Under B, `q` belongs in M2 with comments, and M5 loses the provider interface.
  Under A it stays in M5.

**Where it stands (2026-12-11).** Option C, in a simpler form than the table gives it. The
built-in assistant is a requirement. The viewer's tools are offered to every agent, so the
infrastructure is the same whoever answers, and the built-in assistant is one caller of it. It
connects in one of the two ways in [D10](#d10-assistant-runtime): a wrapped coding agent's
client, or an API key.

What is left is where `q` goes. *(Proposed.)* To the built-in assistant, since it answers in
seconds and that is what `q` is for. In a review, the question blurb also offers the agent that
submitted the change, for questions about why. Before a connection is set up, the blurb shows
the ways to connect. The measurements in spike 3 apply to the path through the submitting agent.

## D17: Agent-facing guidance assumes capable agents

**Status.** Accepted 2026-12-11. Stated by the owner as a principle of the project.

**Question.** How should Review Master talk to agents, and how much should its interfaces constrain
them?

**Decision.** Everything agents read or call is designed for agents that are capable, responsible
and trustworthy, and that are getting more so quickly. Guidance states goals and reasons. Interfaces
check facts. Rules about behaviour exist only for problems that keep happening, and they are
removed when the problem stops.

**Why.** Many tools were built when agents were much weaker. Their instructions assume an agent
that must be told every step and warned off every mistake. Those instructions did not age: with a
better agent they are at best noise in its context, and at worst they forbid the sensible thing and
make the tool useless. Guidance written from fear of what an agent might do wrong becomes the
problem itself. The cost of the opposite error is small: a capable agent that was given a goal and
a reason and still makes a mistake is corrected by the review, which is what this tool is.

**What it covers.** The MCP tool descriptions and schemas, the CLI's help text, `get_guidelines` and the default rubric,
error and warning messages, the prompt given to a coding agent's client when Review Master starts
one, this repository's own `AGENTS.md`, and anything Review
Master writes into a repository's agent instructions.

**The tests a piece of guidance has to pass.**

| Test | Fails it |
| --- | --- |
| Would it still read as sensible to an agent far better than today's? | Step-by-step procedures. Warnings in capitals. The same instruction three times. |
| Does it give the reason? | "Never do X", with nothing about what X would break. |
| Is it there because of a problem seen more than once in real use? | A rule for a case that someone imagined. |
| If it is a workaround for a weakness, is it in text and not in the interface? | A required field, an extra call or a refused submission that exists only to force a habit. |
| Is it short enough that an agent with little context to spare would still want it? | Anything that repeats what the schema already says. |

**What is still enforced, and why it is not distrust.**

- **Facts.** A commit that does not exist or a path that is not in the tree is refused, because
  there is nothing sensible to do with it.
- **What a review is for.** The reader sees every changed line whatever the agent listed. The
  response is the reader's. These hold for a perfect agent too.
- **Hostile input.** Text from a repository is untrusted wherever it reaches a model. That is
  about the text, not about the agent.
- **Things outside the agent's control.** Idempotency keys exist because responses get lost. Wait
  lengths are chosen by the daemon because clients have time limits.

**How rules are added and removed.** A rule about behaviour is added with a note of the problem it
answers and where it was seen. When the guidance is revised, each such rule is tried without, with
current agents, and deleted if the problem does not come back. Removing is the default direction.
The guidance should get shorter over time.

**What it changed when adopted.**

- The item note's length became a suggestion. A longer note is folded in the list, not refused.
- `get_guidelines` is not required before a submission.
- The workflow in the tool descriptions was rewritten as reasons
  ([mcp-api.md](mcp-api.md#what-the-agent-is-told-to-do)).
- [D4](#d4-enforcing-a-blocking-review) describes the gate as an optional check for slips.

**What would change it.** Nothing foreseen. If agents in general became less trustworthy, the
answer would be boundaries outside the agent, as in D4's hosting option, and not longer
instructions.

## D18: The submission sets the response options

**Status.** Raised by the owner on 2026-12-11 and adopted as the working design. The parts added
while writing it down are marked as proposed.

**Question.** What can you answer to a review, and who decides?

**What it replaced.** The first design fixed the answer to a code review as a verdict, approved or
changes requested, declared by the kind. Each item was marked accepted or needs changes, and a gate
made approval depend on those marks. The owner's objection: that backs the tool into a corner. A
review sent only to show you something needs one answer, *Seen*. Another needs accept and reject.
Another needs three alternatives. And even with accept and reject, the natural thing is to comment
where you have something to say and then answer the whole, not to put a yes or no on every file.

**Decision.**

- **The submission sets the options.** The agent that submits a review says what answers it
  offers. An option is an id, a label and an optional line saying what the agent will do with it.
  The reader shows the label as written. Advice on wording belongs in the configurable
  [agent instructions](configuration.md#what-agents-are-told-is-configuration-too).
- **A response is the option chosen, plus a note.** Comments carry the detail.
- **Nothing is fixed as accept or reject.** They are one set of options. No part of the core is
  built around them.
- **No verdict on each item.** Items are checked off as read. A check-off is a reading aid and not
  a judgement.

**Why it belongs in the core.** The viewer and agent need the same record of the
choice, including its description, on the revision the reader saw. The agent
decides what to offer, as in [D17](#d17-agent-facing-guidance-assumes-capable-agents).
[D4](#d4-enforcing-a-blocking-review) lets a hook name an exact answer separately.

**What was added in writing it down (proposed).**

| Addition | Why |
| --- | --- |
| **Defaults.** No options sent means *Approve* and *Request changes* for a blocking review, and *Seen* for a non-blocking one. | Nothing to think about in the common cases, and no required field. |
| **A choice carries its id, label and optional description.** Every option gets equal emphasis. | A branch comparison can offer *Keep A* and *Keep B*. Neither choice needs an extra verdict. |
| **By default every answer is available from the start.** A repository can require every listed item to be checked before answering. | The same reading rule applies to all choices, however they are worded. |
| **Check-offs are not events.** The agent sees how far you have read as counts, and is not woken by them. | A check-off is not something an agent acts on. |
| **`r` opens the options**, and a number picks one. | The key that marked an item "needs changes" is free. |

**Not settled.**

- The owner's sentence began "either the agent that is submitting sets what the options are" and
  did not finish the alternative. Whether you should be able to add or change a review's options
  yourself, in the UI, is open.
- Whether an option can ask for more than a note, for example a number or a choice of its own.
- Whether more than one option may be chosen. A response currently selects one option.

## D19: Mechanism in the core, behaviour in configuration

**Status.** Raised by the owner on 2026-12-11 and adopted as the working design. The owner had no
second concrete example in mind beyond the two below, and the particulars are proposed.

**Question.** Software and the way people use agents are both changing quickly. What should be
fixed in Review Master, and what should a person be able to change?

**Decision.** Build it like a shell. A small set of mechanisms is fixed. The behaviour around them
is data, with good defaults, that the person using the tool can change. The owner's two examples:

- **Option sets.** The MCP server offers the agent sets of answers a review might have, such as
  accept and reject, or seen. They are default examples and not a closed list, and a person can
  change what is offered ([D18](#d18-the-submission-sets-the-response-options)).
- **Guidance.** The instructions that tell an agent how and when to use Review Master (the
  server's instructions, the tool descriptions, the guidelines) can be changed by the person
  using it.

A third example came from the owner later the same day:

- **Selectors.** A person can add a switch of their own to the built-in assistant, with a prompt
  for each option: for example a level of explanation, *Simple* or *Detailed*. It is free-form
  and not there by default, because what people want from an answer differs and will change
  ([assistant.md](assistant.md#selectors-your-own-switches-for-how-it-answers)). This one shows
  the pattern at its plainest: the tool provides the mechanism, a choice whose options carry
  text, and gives it no meaning of its own.

**Why.** A default written today encodes today's way of working. If it is compiled in, the tool
is right until habits change and then it is in the way. If it is configuration, a person whose
habits have moved can move the tool with them, and so can a repository. It also
serves [D17](#d17-agent-facing-guidance-assumes-capable-agents): guidance that a person can edit
is guidance that gets trimmed as agents improve, without waiting for a release.

**Where the line is (proposed).**

| Fixed: the contract | Configuration: the behaviour |
| --- | --- |
| The tools' names and fields | Every word an agent is told: instructions, descriptions, guidelines, warnings |
| The events and their shape | Option sets, and which is the default |
| The stored model: reviews, revisions, items, threads, options, responses | The rubric, review policy, which paths need a blocking review |
| Snapshot and anchor formats | Timings, limits, thresholds, keys, layout defaults |

The test for a new piece of behaviour: if two reasonable people could want it different, or if it
describes how people work today, it is configuration. If agents and the UI all have to
agree on it for anything to work, it is contract.

**What it costs.**

- **More to get right in the defaults.** Most people never change anything, so the defaults carry
  the product. Configurability is not a substitute for them, which is already a priority
  ([overview.md](overview.md#priorities)).
- **Replaced text stops improving.** Someone who replaces the default guidance no longer gets
  better defaults. The settings page shows what differs, and a reset is one action.
- **Support.** "What is my agent being told?" has to have an exact answer. `rvw guidance show`
  prints it.

**Left open.** Whether guidance should be composed from named parts that can be switched on and
off, or is simply text to edit. It starts as text. Further examples of behaviour that should move
out of the core are expected to come from use.

## D20: The viewer's tools are open to any agent

**Status.** Raised by the owner on 2026-12-11 and adopted as the working design. The parts added
while writing it down are marked as proposed.

**Question.** The built-in assistant was designed first, with the tools that drive the viewer as
its private equipment, and "outside agents may use them too" as a later step. Is that the right
way round?

**Decision.** No. The tools are the design. Any agent can call them, including one that was
started separately from Review Master and that you are talking to somewhere else. A built-in
assistant is another caller with the same tools. It has one more, `draft_comment`, which puts a
draft in front of you to post or discard.

The owner's example: with Review Master open, you tell your Claude session "in my rvw window,
point me to the files related to the transaction system". It opens those files in the window that
is already open, and posts the list there with a comment on each saying why it is relevant.

**Why.** The agent you are already working with has the context and is already paid for. Making
the viewer something it can use means help with reading code needs no model inside Review Master
and no key. And the infrastructure is built once: whether or not there is a built-in agent, it is
the same tools.

**Annotations.** Also from the owner. An agent can leave notes on sections of code. Each shows as
a marker beside the lines, and resting on it or clicking it opens a block of text explaining that
section. See [assistant.md](assistant.md#annotations).

**What was added in writing it down (proposed).**

| Addition | Why |
| --- | --- |
| **Three tools:** `get_context`, `show`, `annotate`. Opening a place, a list and a tour are one tool. | Every tool in an agent's list costs context in every session. |
| **Reading code at a snapshot is a separate set of tools**, off by default for outside agents. | A coding agent has its own way to read code. The built-in assistant does not, so it has them on. |
| **A call acts at once.** No offer to accept. A setting turns moves into a notice for those who want it. | An agent you asked is doing what you said. A list does not move the code, and a move is undone with one key. This replaces the earlier idea of an offer you accept. |
| **The call acts on the window you used last** for that repository, and opens one if there is none. | "My rvw window" should need no window id. |
| **Locations from outside agents are checked against quoted text.** | The agent's copy of the code may not be the snapshot in the window. |
| **Annotations come in named sets**, are anchored by quoted text like comments, are kept by the daemon and not written to the repository, and are labelled with the agent that made them. | So they can be hidden, stepped through and cleared, and survive the code moving. |
| **An item's note in a review is an annotation** made at submission. | One concept in place of two. |
| **The viewer tools are in M2**, before the built-in assistant. | They need no model inside Review Master. |

**Costs.**

- An agent with the token can see what you have open and can move your view. That is accepted:
  such an agent already runs as you.
- Annotations are one more thing on the code, beside threads, notes and change marks. They are
  hidden with one key, and a set is cleared in one action.
- Text from an agent appears in your window unasked, if an agent chooses to send it. It is labelled
  with its source and rendered as restricted Markdown.

**Not settled.** How long annotation sets are kept outside a review. Whether you can write
annotations yourself, as notes to yourself or for the next agent.

## D21: A queue and a history, and status that does not follow git

**Status.** The queue and the history are from the owner, 2026-12-11, and are the working design.
Removing merge detection is proposed. The owner raised the concern and did not decide it.

**Question.** A review had four statuses and one inbox of "everything waiting for you". Two things
were unclear. The documents did not say where a review went once you had answered it, or how you
got back to it. And one transition, closing a review when the daemon found its work merged, made
status depend on the state of the git repository, which the owner was uneasy about.

**Decision.** You see two lists. The **queue** is what is waiting for you. The **history** is
everything you have dealt with, and you can go back to any of it. Responding moves a review from
one to the other. See [review-model.md](review-model.md#queue-and-history).

**Delegated decisions.** You can give your answer to a coding agent, including the
author. It records the option you chose on the revision you read, closes the review,
or does both together. “Use A and send the next revision” needs an answer while the
review stays open. “Looks good, close it” needs a saved approval and an end to the
discussion. The action records the agent session, applies the revision's reading
policy and leaves private drafts and the reader's undo window alone.

**What was added in writing it down (proposed).**

| Addition | Why |
| --- | --- |
| **The four statuses stay as stored.** `pending` is the queue. `responded`, `withdrawn` and `closed` are history. | An answer can lead to another revision. Closing or withdrawing ends the review. |
| **No status changes because of git.** Closing a review when its head is found merged is removed. | It worked for some reviews and not others: a squash or rebase changes commit ids, a question has no commits, and uncommitted work is on no branch. With a history, it also changed nothing you see. |
| **Withdrawn and closed both end a review.** Neither can take a revision. | Withdrawal cancels the request and excludes it from hook checks. Closure preserves a delivered answer. Both keep the history. |
| **A revision brings a review back to the queue.** A reply on a thread does not. It marks the history entry. | The queue is for what needs an answer. |
| **A history entry keeps its pinned commits**, and nothing is removed by default. | A history you can go back to has to be able to open the code. This replaces archiving after a retention period. |

**Costs.**

- Pinned commits of abandoned work stay in the repository until you remove the entry or set an age
  limit. Git cannot collect them while they are pinned.
- A reply on an answered review is easier to miss than something in the queue.

**Not settled.** Whether status should follow git at all is the owner's to decide: the proposal is
that it does not. Whether a reply that asks you something should return a review to the queue.
Whether a default age limit on history is wanted.

## D22: Exploring and reviewing are one system

**Status.** Proposed. The owner raised the question on 2026-12-11: opening a repository to learn it
and reviewing an agent's change looked like two separate systems, and one would be preferable.

**Question.** Are they two systems? If so, can they be joined, down to one state machine?

**Answer.** Both open a code snapshot in the same viewer. A review adds a request for you to
answer. Exploring works without a request. See the
[diagram and table](overview.md#exploring-and-reviewing-are-one-system).

Most of this was already so. The viewer has no modes ([D13](#d13-a-diff-is-a-layer)). The tools
that drive it take a repository or a review ([D20](#d20-the-viewers-tools-are-open-to-any-agent)).
An item's note in a review is an annotation. What made it feel like two systems was that the
documents never said it in one place, and two joins were missing.

**One lifecycle, not a merged one.** The statuses and the queue belong to what is asked. Exploring
asks nothing, so it has no status. That is the same machine with nothing in it, and not a second
one. Giving an exploration a status, a placeholder option or an entry in the queue would make it
look joined and add states that mean nothing. Threads keep their own small set of states in both
cases, as they did before.

**The joins (proposed).**

| Addition | Why |
| --- | --- |
| **A comment made with no review belongs to the repository.** It is an ordinary thread, and agents find it in the repository's open threads. | `c` did nothing outside a review, which was the clearest sign of two systems. Notes you make while reading code are worth as much to the next agent as notes on a diff. |
| **A thread, and its events, can be stored with no review**, under the repository. On the working tree it records the path, the quoted text and the file's content id, and writes nothing to the repository. | The stored model hung every thread off a review. The review record itself is not split or renamed. |
| **A repository open in the viewer shows the reviews waiting on it**, where the reading list would be. | The queue was the only way into a review. |
| **Opening a review from a repository stays in the same window**, and a file in both stays open at the same place. Leaving the review puts the repository back. | A review is the repository at a particular comparison, with a list and a request added. It should feel like that. |

**Reading lists.** Both uses have author-defined sections and check-offs. A review keeps a list for each
revision. Exploring has one current list per repository ([D24](#d24-solid-code-a-plain-header-and-a-curated-reading-list)).

**Costs.**

- Comments with no review have no agent waiting for them. One may sit unread until an agent next
  starts work in that repository.
- The viewer's header and panels have to make clear whether a review is open, since the same
  window now moves in and out of one.

**Not settled.** Whether a repository you explored appears in the history, with the comments and
annotation sets made there. [D21](#d21-a-queue-and-a-history-and-status-that-does-not-follow-git)
defines the history as reviews you dealt with, and this would widen it. It goes with the question
[D20](#d20-the-viewers-tools-are-open-to-any-agent) left open, of how long annotation sets are kept
outside a review. Also whether you can start a review yourself from what you are looking at, for
example to ask an agent to look at a range of commits.

## D23: Changes from the outside review of 2026-12-11

**Status.** Proposed. None of this has been put to the owner yet.

**What happened.** At the owner's request a GPT-6.3 Astra agent, at high reasoning effort, read
the whole design at commit `64005f5`. Its judgement was to go ahead with the spikes and to revise
the review model before a schema is fixed. It sent seven findings it called must fix, eleven it
called should fix, nine minor ones, and a table of facts about other tools. Each finding was
checked against the documents before anything was changed, and all seven of the first group held.

**What changed, and where.**

| Finding | Change |
| --- | --- |
| *Go on* could have let a merge through, and an old review of a tree could pass the gate while a new blocking one waited. | A hook names the review, revision and expected answer. A pending blocking review of that tree still stops it. [D4](#d4-enforcing-a-blocking-review), [review-model.md](review-model.md#responding) |
| A revision arriving inside the undo window had no defined outcome. | A response is for one named revision, a held response is stored, and each case has one outcome. [review-model.md](review-model.md#status) |
| Items hung off the review, so an earlier revision could not be reopened as it was. Threads with no review could not be stored. | Each revision keeps its own list, check-offs, options and rules. Threads and events can belong to a repository. [review-model.md](review-model.md#vocabulary) |
| A waiting agent could miss the end of a review, and one position across several reviews could lose events. | The default wait wakes on anything that changes whether to wait. The cursor is opaque and holds a position per review. [mcp-api.md](mcp-api.md#wait_for_feedback) |
| One listed line covered a whole block of changes, and a context item's check-off always carried over. | Coverage advice for the agent includes changed lines and changes with no lines, and a check-off carries only when what it pointed at is the same. [review-model.md](review-model.md#who-chooses-the-list) |
| A repository's file could supply text that reached agents as instructions. | A repository's guidance is returned by `get_guidelines` only, marked as the repository's. [configuration.md](configuration.md#what-agents-are-told-is-configuration-too) |
| The accuracy bar could be passed by rarely jumping, and 200 identifiers could not support it. | Errors are counted over jumps, the sample is widened, and several answers mean a list. [code-intelligence.md](code-intelligence.md#measuring-it) |
| The cache key, and trust in an index found in the repository. | The language is part of the key. A found index's answer is used for a jump only where the parser does not disagree. [code-intelligence.md](code-intelligence.md#using-what-is-already-there) |
| The pointer rules left cases open. | Rules for scrolling, focus and rows that change height. [ui.md](ui.md#pointing-not-a-cursor) |
| Results lacked fields a caller needs, and the two interfaces were said to offer the same operations when a few are commands only. | Fuller results, rules for keys and callers, a table of which operations are where, examples of `show` and `annotate`. [mcp-api.md](mcp-api.md#which-operations-are-where) |
| The spikes left out some of the hardest budgets. | An end-to-end path in spike 2, a client test in spike 3, and a fourth spike that models the lifecycle. [roadmap.md](roadmap.md#spikes) |

**Left to the owner**, and written into the [open questions](roadmap.md#open-questions) without
being decided:

- Where snapshots of uncommitted work are kept. The review recommends a store the daemon owns.
- Whether the first milestone is cut down.
- Whether Claude Code's terms allow the lock-down, which decides whether that connection is
  offered ([D10](#d10-assistant-runtime)).

**Not taken up.** The security section now says what has to be specified before the daemon serves
code, and does not yet specify it. The review also asked for rules on what a snapshot of
uncommitted work does with symbolic links, sparse checkouts and line-ending conversion. Those are
listed with the open question and not designed.

**What was and was not checked.** The versions of the three clients and the existence of the
options named were checked here. The vendors' pages on terms, time limits and billing were read by
the reviewer and are recorded as reported. The reviewer ran no model and used no one's
credentials, so nothing about isolation or billing was tested.

## D24: Solid code, a plain header and a curated reading list

**Status.** From the owner, 2026-12-11, in feedback on the [mockups](mockups/README.md). Two
placements are still open and are being tried in mockups: where the current item's note sits, and
how you move between reviews and repositories.

**Decided.**

| Subject | Decision |
| --- | --- |
| Code | Nothing is inserted between lines of code. Threads, drafts, questions and annotations are markers beside their lines, and what they hold opens over the code. |
| Reader surfaces | Use background colors to separate Files, code and the scrollbar. Keep lines where they carry meaning, including the boundary between comparison sides and the active line marker. |
| Find | Open a focused card in the center of the window. After Enter, keep it over the toolbar at the top center of the code pane. The code stays in place until the reader follows a match. |
| Marks strip | The right edge shows the whole file zoomed out with a coloured mark for each annotation, comment and question. Clicking a mark goes to it. |
| Right panel | The lists of threads and of annotations in a file are dropped. The note is the only thing in the old panel that was wanted. (The panel itself returned in [D26](#d26-a-right-panel-that-can-be-put-away).) |
| Header | Title, a *Blocking* mark only when the review is blocking (no "non-blocking" label; how it is stored is left to the implementation), and the response options. No counters for priorities, unlisted files or must-fix threads, and no sign of whether an agent is listening. |
| File explorer | Shows every file, with added, modified and deleted marked when there is a comparison. |
| Reading list | Curated: written by an agent, or added to by you. Nothing is put into it automatically from the diff, so there are no unlisted items. Operations to add to a list are wanted in the CLI and MCP. Putting a whole diff into a list is possible on request and is not the default. |
| Opening a range | Leave context above the first requested line. Aim for the midpoint of the first range one third of the way down the visible code, keeping its start visible. |
| Exploring | A repository with no review can have a reading list too, made by an agent on request. This fits [D22](#d22-exploring-and-reviewing-are-one-system). |

**What this replaces.** The earlier design had the daemon add an *unlisted* item for every change
the agent's list did not cover, and counted them in the header. The other documents now follow
the curated design.

**Still open.**

- Where the note sits: under the open item in the reading list, as a line above the code, or as a
  card over the empty side of the code.
- How you move between reviews and repositories. See [D25](#d25-one-list-of-everything-and-plain-comment-and-question-boxes).
- Whether a changed file that is in nobody's list should be pointed out anywhere other than in the
  file explorer.
- Whether a peek panel may still open between lines, since it shows code and not a block of text.

## D25: One list of everything, and plain comment and question boxes

**Status.** From the owner, 2026-12-11, in feedback on round 2 of the
[mockups](mockups/README.md). On 2026-12-12 the owner confirmed that interpreting a
comment belongs to the model. The launcher remains the reference for moving between reviews.

**Decided.**

| Subject | Decision |
| --- | --- |
| The list | Everything is in one list, newest first by default. There are no sections for "waiting on you", for repositories or for history. |
| Filtering | A filter, not a set of menus: by repository, and by blocking or not. Sorting can be changed. |
| Resolved | Items that are dealt with are *resolved*. They are folded at the bottom of the list and can be unfolded. Items that are not resolved stay in the list. You can resolve an item yourself. |
| Comment box | `c` opens a comment box. It is a comment and nothing else: no intent to pick. |
| Question box | `q` opens a question box. A box never changes from one kind to the other. |
| Sidebar tabs | Tried in round 2 and dropped. |

**How this maps to the model.** *Resolved* is the reader's word for what
[D21](#d21-a-queue-and-a-history-and-status-that-does-not-follow-git) calls history: a review that
is responded to, withdrawn or closed. Resolving an item yourself is closing it. The queue is the
list above the fold. Nothing in the stored statuses changes.

**Comments (accepted 2026-12-12).** People and agents write what they mean in the comment.
The model reads those words and decides how to handle them. Review Master asks neither party
to classify the text, including in prompts, tool descriptions and schemas. New comments carry
no intent field. Old threads remain readable. Thread state, such as resolved or reopened, still
records what happened to the discussion.

A question for the submitting agent is a comment. `q` asks the built-in assistant and is
answered [in place](ui.md#asking-in-place).

**Still open.**

- **Rail or launcher.** Round 3 drew both: a rail at the far left that holds the one list, and a
  launcher that opens from the top left and takes the whole window. The owner chose the launcher
  as the reference for now (2026-12-11). It has room to show reviews (open, then resolved) beside
  repositories, and the review screen keeps the width a rail would use.
- **Exploring.** With the launcher, exploring starts from the repository list and is not an item
  among the reviews. Whether an exploration is something you resolve is not settled.

## D26: A right panel that can be put away

**Status.** From the owner, 2026-12-11, after seeing rounds 2 and 3 of the
[mockups](mockups/README.md) with no right panel. What goes where is still open.

**Decided.**

- There is a right panel, and it can be put away. The left panel can be put away too.
- Three things need a home:
  - **A chat with the assistant.** This is also how a reading list gets written when there is
    none: you ask for one.
  - **The note for the open file or item**, for example an agent's overview of the file.
  - **The summary of the whole review.**
- The panel does not get back the lists of threads and annotations that
  [D24](#d24-solid-code-a-plain-header-and-a-curated-reading-list) dropped.

**Working reference.** Of the arrangements in round 4 the owner called C3 "getting close"
(2026-12-11). The right panel is the assistant. The button that puts the left panel away sits at
the far left of the header, before the launcher button, and the one for the right panel at the
far right. This is a reference, not yet final. Two parts of it have since been settled by the
owner:

- **The note** is one line above the code that expands to the whole note and collapses again.
  The owner: stick with that for now, and drop the "HIGH, 1 of 5" text from it completely, so it
  is only the note and the control. The control appears only when the full width of the bar
  leaves content hidden. In that case the whole bar toggles the note, with a button for
  keyboard use. Both states keep the same top alignment and Markdown formatting.
- **The summary** is not a card over the code, which is what C3 first drew. A *Summary* button
  in the header, beside the response options, shows and hides it. It opens as a box at the top
  right that covers everything there except the header, the assistant included, and is big
  enough to read a real summary without being huge
  ([mockup C8](mockups/README.md#c8-the-summary-open)). The owner on seeing it: "you nailed
  it". Proposed: it is open the first time a
  review is opened and stays closed once closed; `i` and the button toggle it, and `Escape`
  closes it.

**What this needs from the model.** Nothing new for the summary: a review already carries one,
written by the submitting agent ([mcp-api.md](mcp-api.md)). The assistant needs an operation that
writes or adds to a reading list, which is the same operation issue #17 adds for agents and for
the reader.

## D27: Questions are answered where they are asked

**Status.** From the owner, 2026-12-11. The choice of `Shift-q` for the second key is proposed.

**The question.** A question about a place in the code could be answered in a box at that place,
or it could pass the place to the chat and be answered there.

**Decided.** Both are supported, and in place is the default.

- `q` opens a question box at the target, and the answer appears in that box. Each question keeps
  its own answer, several can be open at once, and the answer is read beside the code it is about.
- A second key asks about the target in the chat: it opens the right panel with the place
  attached. Proposed key: `Shift-q`.
- `a` opens the chat with no question about a particular place, as before.

**Why in place is the default.** Reading an answer in the panel means looking back and forth
between the panel and the line, and it needs the panel open. Several questions in one chat run
together. The cost of answering in place is finding the answer again after moving on, which the
marker beside the line, the mark in the strip and a notice when the answer arrives take care of.

**One thing underneath.** A question in a box and a message in the chat are the same thing: a
conversation with the assistant that may have a place attached. A box can be continued in the
chat, and the chat's history includes what was asked in boxes.

**This replaces** the proposal in [D16](#d16-who-answers-a-question) that a question box could
also be sent to the submitting agent. A box never changes what it is
([D25](#d25-one-list-of-everything-and-plain-comment-and-question-boxes)).

## D28: Model, effort and selectors are set in the assistant panel

**Status.** From the owner, 2026-12-11. The names of the settings are proposed.

**Decided.**

- The assistant panel has a place to pick the model and the effort, and to change any selectors
  you have set up (a verbosity choice, for example). It is beside the message box.
- A selector is shown as a drop-down list. It is a list of options, not a pair of buttons, and it
  may have any number of them.
- A question box is never configured when you open it. Pressing `q` and then choosing a model
  would be a nuisance.
- What a question box uses is one of two things, chosen by a setting:
  - **the same as the panel**, which is the default and the simplest; or
  - **defaults of its own**, for someone who wants quick questions on a faster model or a shorter
    style than the chat.

**Proposed names.** `assistant.inline` is `"panel"` or `"own"`. With `"own"`, the question boxes
read `assistant.inline_defaults` (model, effort, selector choices). Like every setting, both can
be changed by an agent or from the command line ([D12](#d12-settings)).

**Limits.** Effort only applies where the connection has such a setting. A wrapped client that
does not let the model be chosen per request shows what it is using and offers no picker.

## D29: A compact comparison control that agents can set

**Status.** From the owner, 2026-12-11. The wording between the pickers ("vs") is proposed.

**From the owner.**

- An agent must be able to change what the viewer is showing and what it is compared with.
- The header spelled it out ("at review head 4b77, compared with review base 9c1e"), which takes
  far too much room. It should say which commit you are on and which it is compared with in a
  small space. Icons were considered by the owner and set aside as likely to confuse.

**Form.** Two pickers side by side with "vs" between them: `[sessions-to-db] vs [main]`. The
first is what you are looking at, the second what it is compared with, and each is picked on its
own. With no comparison the second reads *None*, in a different colour from a branch name so
that it is not taken for a branch called "None" (from the owner). Each shows only a name.

**The menu.** A first drawing of the second picker's menu listed kinds of comparison (nothing,
the parent commit, the branch point, the review's base), each with a description and a commit id.
The owner found it overdone. The menu is a title ("Compare with"), a search field, *None* at the
top, and then the branch names.

**Proposed defaults in the MVP.** Both menus show *Working tree* and local branches.
Typing also finds tags. You can enter a commit id or a revision such as `HEAD~1`. Only
*Compare with* offers *None*. In a review, it also offers earlier revisions. The
*Revision* control changes which submission you are reading. *Submitted* returns to
that submission’s original comparison.

A single merged control (`main -> sessions-to-db`) was drawn first and rejected by the owner: the
two must be separate. What was wrong with the original was only the amount of text.

**For agents.** `show` takes `at` and `compare`, so an agent can set either in the window the
owner has open, and `rvw show --at --compare` does the same from the command line
([mcp-api.md](mcp-api.md#show-and-annotate)). `get_context` already reports both.

## D30: File filters in the explorer

**Status.** From the owner, 2026-12-11. The details listed last are proposed.

**From the owner.**

- The explorer had a switch between all files and changed files. That is replaced by a filter
  panel that drops down.
- Include and Exclude match paths. Contains and Lacks filter by the text inside a file.
  Changed only narrows a comparison to files that differ.
- There is no "all" option. All is the default, and you turn filters on.
- An agent can set these filters and the [comparison](#d29-a-compact-comparison-control-that-agents-can-set)
  while the owner is reading.

**Form.** A *Filter* button at the top of the explorer, which shows how many filters are on. The
panel has one field each for Include, Exclude, Contains and Lacks, a Changed only checkbox during
comparisons, and a *Clear* button
([ui.md](ui.md#filters), [mockup](mockups/README.md#c7-the-file-filters-open)).

**Proposed, not yet confirmed.**

- The filters that are on apply together.
- Include and Exclude match the path from the root of the repository.
- Contains and Lacks search the selected snapshot for literal text, ignoring case. One scan
  checks both conditions. Only files that can be searched pass a content filter.
- Changed only is hidden and inactive when nothing is being compared. *Clear* resets it too.
- The filters narrow the explorer only, and stay on when the file or the comparison changes.
- `Shift-e` opens the panel.

**For agents.** `show` takes `files`, with a field for each filter, beside `at` and `compare`
([mcp-api.md](mcp-api.md#show-and-annotate)). The rule is general: whatever the owner can set
about what the window shows, an agent can set too. Proposed: the same call later covers the
other view choices (unified or split, changes only) if that is wanted.

## D31: A pull request can be reviewed, and its description is the summary

**Status.** From the owner, 2026-12-11. How it is done is proposed. Nothing here is built yet.

**From the owner.**

- Review Master should be usable for reviewing pull requests.
- The summary of the whole review can be pulled from the pull request: its description goes where
  an agent's summary would go.

**Proposed form.**

- `rvw pr <number or URL>`, run in the repository, opens a pull request as a review. The title is
  the pull request's title, the summary is its description, and the two commits compared are its
  base and its head. The summary card says it came from the pull request and links to it.
- The description is Markdown and is rendered as Markdown is elsewhere.
- There is no reading list until someone writes one
  ([D24](#d24-solid-code-a-plain-header-and-a-curated-reading-list)). The assistant can be asked
  for one.
- Running it again after the pull request has new commits adds a revision and refreshes the
  summary.
- An agent can already do the same by hand: it submits a review and passes the description as
  `summary`. Nothing new is needed for that.
- The pull request is read through the hosting service's own command-line tool that the owner
  has signed in to (`gh` for GitHub, which comes first), run as the owner would run it. The
  daemon does not look for or read tokens, in line with
  [zero-setup.md](zero-setup.md#connecting-the-assistant).

**Not decided.**

- Whether anything goes back to the pull request: comments, or the answer as an approval. Until
  that is decided nothing is written to the hosting service. This is the open question about a
  hosting service in [roadmap.md](roadmap.md#open-questions).
- Whether comments already on the pull request are shown.
- When it is built. The proposal is after the first usable version.

## D32: The sections of a reading list are free-form

**Decision (the owner, 2026-12-12).** Free-form sections are part of the MVP. The model
and agent interfaces support them before the web client is built. The author names the
sections and sets the reading order. The program has no built-in section names.

**Why.** An agent explaining a change may want to walk through authentication and then the
web front end. Another list might follow a request from its entry point to storage. The author
knows which order makes the code easiest to read.

**Shape.** There is one level. A section holds items. Each item has a checkbox and sits a
little indented under the title. The list header shows progress, for example "3 of 11 read".
An eye button hides checked items, including sections left empty by the filter, and shows them
again. The total stays visible. This works for a review and for a list made while exploring.

**Applying the decision (proposed for the MVP).**

- An author can also leave items ungrouped. An empty list stays empty. A reader can add an
  item to a section or leave it ungrouped. The note belongs to the item.
- A name carries no special rank, colour or policy. The explorer dot means the file is on
  the list. A move between sections is a move, and keeps a check-off on unchanged content.
- The rubric can offer advice. It imposes no categories, quota or priority field. Old
  priorities remain readable as ordinary section titles for compatibility.
- Changes under `.review-master/` get a separate policy notice. The daemon leaves the
  author's list and section names alone, including when the file was left off the list.

[Mockup C9](mockups/README.md#c9-sections-the-agent-named) shows a list arranged this way.

## D33: An item the owner added is the owner's

**Status.** Proposed, 2026-12-12, by the agent orchestrating the build, to settle a bug found in
review. Not yet confirmed by the owner. It is built this way in the store.

**The problem.** A reading list is written by an agent and the owner can add to it
([D24](#d24-solid-code-a-plain-header-and-a-curated-reading-list)). When the agent then sent a
new list, by amending or with a new revision, an item the owner had added could disappear without
anyone being told.

**The rule.** An item the owner added stays until the owner removes it. An agent's new list
replaces the items agents wrote and keeps the owner's, with their check-offs. Where the agent's
list names the same place as one of the owner's items there is one entry: it stays the owner's,
keeps the check-off, and takes the agent's newer note and position
([review-model.md](review-model.md#who-chooses-the-list)).

**Open.**

- An agent can rewrite the note on an owner's item by listing the same place, and the owner's
  text is not kept. Whether that is right is for the owner, with
  [D32](#d32-the-sections-of-a-reading-list-are-free-form).

**Implemented in the store.** You can remove one of your own additions. If the file
disappears in a later revision, the item remains and is marked missing. The viewer needs
to show that state and offer removal. See issue #22.

## D34: Project scope

**Decision (the owner, 2026-12-12).** For now Review Master covers **code review and
code exploration**. Other review types are outside the project. This can be reconsidered.

**Why.** Asking a standalone question, reviewing a plan or judging a design decision can
need different ways to present the work and gather an answer. The owner would consider
separate projects for those problems.

**What stays.** You can ask about code in a comment. The planned assistant can answer
questions about the code you are looking at. A review can offer its own response choices
([D18](#d18-the-submission-sets-the-response-options)). The same viewer opens a repository
with or without a review, and a comparison is optional.

**What changes.** The queue holds code reviews. There is no work planned for standalone
question cards, other submission types or review plugins. This sets aside
[D8](#d8-plugin-mechanism) and the former question and plugin milestones. Keep the
existing store and saved reviews readable. A new abstraction needs a use in code review
or exploration.

## D35 Documentation beside the code

**Decision (the owner, 2026-12-12).** Show a resolved name’s signature, provenance
and a short excerpt from the declaration as soon as the name is underlined.
Use the free space beside the code, aligned with the line. When space is tight,
show a compact card above the code. Keep the source still.

**Presentation (#192).** Use the source palette for recognizable parts of
the declaration, including offline references. Preserve the signature text.
Allow long declarations to wrap so the name stays visible. Keep the owner
and location with the provenance. Show paragraphs, emphasis,
lists, code examples and common parameter, return and exception descriptions
in the card. The pointer and keyboard share the same rendering. Use only
text that has arrived with the links or ships with the reader. Treat HTML
and link destinations as text.

**Why.** Reading often involves checking several names in quick succession.
The reader can keep their place while looking up what each one does. The
[parser](code-intelligence.md#tier-0-the-parser) already sees the declaration in
the saved snapshot. It can supply the text with the links, without a language
server or a request on pointer movement. External references are separate.
