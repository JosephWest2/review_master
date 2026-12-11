# Architecture decisions

Each entry gives the question, the options, a recommendation and what would change it. All are
**proposed**. An entry becomes **accepted** when the owner agrees, and the date is recorded here.

| # | Decision | Status |
| --- | --- | --- |
| D1 | Application shell | Proposed |
| D2 | Code viewer | Proposed |
| D3 | Navigation without a language server | Proposed |
| D4 | Enforcing a blocking review | Proposed |
| D5 | One Rust daemon | Proposed |
| D6 | Feedback delivery | Proposed |
| D7 | Where highlighting happens | Proposed |
| D8 | Plugin mechanism | Proposed |
| D9 | Git library | Proposed |
| D10 | Assistant runtime | Proposed |
| D11 | Voice providers | Proposed |

## D1: Application shell

**Question.** What does the UI run in?

| Option | For | Against |
| --- | --- | --- |
| **Web client served by the daemon**, opened in a browser tab or an app-mode window | Nothing to package. Works from a second machine. Plugins can run in sandboxed frames. Fast to build and to change. | No native menus or global shortcuts. Some keys belong to the browser unless it runs in an app-mode window. |
| **Electron** | The same engine everywhere, so one set of performance numbers. Full control of the window and keys. | Largest install and memory. A second runtime (Node) to keep secure and updated. |
| **Tauri** | Small. The host process is Rust. | Uses the system webview. On Linux that is WebKitGTK, which is slower than Chromium and has driver-specific rendering problems. Behaviour differs per platform. |
| **Native Rust GUI** (GPUI or similar) | Best frame times and memory. One language. | The code viewer, text selection, comment UI and accessibility are all built by hand. Pre-1.0 frameworks. No access from another machine. Plugins need a custom runtime. |

**Recommendation.** The web client, with no shell, for the first milestones. The daemon does the
heavy work in every option, so the shell changes startup time and memory more than it changes how
the review feels. Decide on a packaged shell after milestone 2, by running the real client in each
candidate against the budgets in [overview.md](overview.md#performance-budgets).

**What would change it.** If the web client cannot meet the scroll and open budgets in spike 2, the
native option becomes the main candidate, and D8 has to be revisited with it. If browser-owned keys
make the keyboard model unworkable, a shell moves earlier.

**To confirm.** The state of a Chromium-based runtime for Tauri, which would remove its main
drawback on Linux.

## D2: Code viewer

**Question.** How is the diff and code view built?

| Option | For | Against |
| --- | --- | --- |
| **Custom virtualized read-only renderer** over rows from the daemon | Exactly the model needed: precomputed tokens, removed lines as real text, comment rows, one row model for unified and split. Small. | Selection and copy across rows that are not rendered, find-in-file and screen-reader support have to be built. |
| **CodeMirror 6**, read-only, with decorations | Mature viewport virtualization, selection, search and accessibility. | Its unified diff shows removed text as widgets, not as document text, so navigation on removed lines is awkward. Tokens from outside its own parser work against its design. More code than is used. |
| **An existing diff component** (for example `@pierre/diffs`) | Diff layouts, highlighting and virtualization already built. | Highlights in the client with its own engine, so the daemon's tokens and symbols are not what is drawn. Whole-file view, navigation hooks and comment rows may not fit. Needs evaluation. |
| **Monaco** | The VS Code editor, with a diff editor. | Large, built for editing, hard to restyle. The opposite of the goal. |

**Recommendation.** The custom renderer. Review needs none of what makes an editor complex, and the
features it does need are easier to build on a plain list of rows than to bend an editor towards.

**What would change it.** Spike 2 builds a throwaway version of the custom renderer and the same
view in CodeMirror 6, and measures both against the budgets. If selection and search in the custom
renderer turn out costly, or CodeMirror meets the budgets and its handling of removed lines is
acceptable, CodeMirror wins.

## D3: Navigation without a language server

**Question.** How does go-to-definition work on a diff, with no checkout and no build?

**Recommendation.** Three tiers, described in
[code-intelligence.md](code-intelligence.md#go-to-definition-in-tiers): a parser-based tier that is
always on, an optional attached index (SCIP) for precision, and an optional live language server.
When the parser tier is unsure, it shows a ranked list.

**Why not only a language server.** It needs a checkout and usually a build, takes time to warm up,
covers one snapshot, and may run code from the change under review.

**Why not only the parser.** It has no types, so some lookups are ambiguous. A tool that sometimes
jumps to the wrong place without saying so would not be trusted.

**What would change it.** Spike 1 measures the parser tier against a language server on real diffs.
If a language misses the bar, the attached index becomes the recommended setup for it. If most
languages miss it, the tiers are reordered: attached index first, parser as the fallback.

## D4: Enforcing a blocking review

**Question.** A blocking review means the agent should not merge until it is approved. What makes
that true?

| Option | For | Against |
| --- | --- | --- |
| **The agent waits** because the tool tells it to | No setup. Works everywhere. | Depends on the agent following instructions. |
| **`rvw gate`** in a git hook or CI step | A real check: the push or merge fails. Local. | Each repository has to install the hook. Hooks can be skipped. |
| **A status on the hosting service** | Enforced where merges happen, with branch protection. | Ties a local tool to a service and to credentials. |

**Recommendation.** The first two. The tool descriptions tell agents to wait, and `rvw gate` gives
repositories that want a hard stop a way to have one. Leave the hosting integration until there is a
need for it.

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

**To confirm.** Tool-call time limits in each client set the longest safe wait. Newer revisions of
MCP may offer a better primitive for long-running calls. Spike 3 covers both.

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

## D8: Plugin mechanism

**Question.** How do users add kinds of review?

**Recommendation.** Two levels, described in [extensibility.md](extensibility.md#plugins):
declarative kinds that are a manifest with no code, and renderer plugins that add a web bundle
running in a sandboxed frame. No plugin code runs in the daemon.

**Why.** Most kinds are a schema and an arrangement of standard blocks, and need no code. The ones
that need a custom view (3D, video) need it in the UI, where a sandboxed frame contains them safely.

**What would change it.** A native UI (D1) would have no frames to sandbox in, and would need
another approach, such as plugins as separate windows or WebAssembly components.

**Not decided yet.** The exact message API for renderer plugins, and how plugins are distributed and
versioned. Both wait until the first declarative kind exists.

## D9: Git library

**Question.** How does the daemon read repositories?

| Option | For | Against |
| --- | --- | --- |
| **gitoxide (`gix`)** | Pure Rust, fast, safe to use from many threads. Tree diff with rename tracking and blob diff are built in. | Some features are still incomplete, so a fallback is needed. |
| **libgit2 (`git2`)** | Complete and well known. | A C dependency. Its repository handle is awkward to share across threads. |
| **The `git` binary** | Always correct, always complete. | A process per operation is too slow for per-file reads. |

**Recommendation.** gitoxide for all reads, with the `git` binary as the fallback for anything it
lacks. The daemon's only write, creating and deleting refs under `refs/review-master/`, can use
either.

## D10: Assistant runtime

**Question.** The built-in assistant is a model with tools. What runs the loop?

| Option | For | Against |
| --- | --- | --- |
| **A small loop in the daemon**, written against provider APIs behind one interface | In-process access to the index, so tool calls cost microseconds. Full control of streaming, so show tools act the moment they arrive. Any provider with an API key. No extra runtime. | Tool-use loops, streaming and prompt caching are written and maintained here, once per provider API. |
| **An agent SDK or a coding agent's CLI as a subprocess**, given the tools over MCP | The loop, context management and caching already exist. Could use an existing subscription instead of a key. | A second runtime to install. Slower to start. Tied to one vendor. Brings tools (file edits, shell) that must be reliably switched off. |

**Recommendation.** Both, behind one interface, with the small loop as the main path.

The assistant's job is narrow: a handful of read-only tools and a handful of show tools. The latency
of the first visible action is the thing users will feel, and it is best when the loop and the index
share a process. So when a provider key is available, the daemon runs its own loop.

The second option earns its place because of setup. Someone using Review Master almost certainly has
a coding agent installed and logged in, and running the assistant through that client means the
assistant works with no key and no configuration at all. It is used when no key is found.

Because the tools are defined once and can be served over MCP, the second path adds a backend, not a
second design. It is also the mechanism that would let an outside coding agent drive the viewer.

**To confirm, per client.** That it can run headless with its own tools (file edits, shell)
reliably switched off, that this use is within its terms, and what the added latency is.

**What would change it.** If the installed-client path is slow or cannot be locked down, it is
dropped and the fallback is the one-field key prompt. If keeping two provider APIs working costs
more than expected, the installed-client path becomes the main one.

## D11: Voice providers

**Question.** Dictation needs speech recognition. Which provider is the default on each platform?

| Option | For | Against |
| --- | --- | --- |
| **The operating system's on-device recognition** | No download. Private. Usually fast. | Not every platform has one. Reaching it needs a native process with microphone permission, which a browser tab does not have. |
| **A local model run by the daemon** | Works everywhere. Private. | A download on first use. Speed and accuracy depend on the machine and the model size. |
| **A cloud transcription API** | Usually the most accurate, on any machine. | Needs a key. Audio leaves the machine. |
| **The browser's built-in recognition** | Zero setup where it exists. | Missing in some browsers. Some implementations send audio to a server. |

**Recommendation.** A provider interface in the daemon, with the default chosen per platform as the
best option that keeps audio on the machine: the operating system's where it is good, the local
model elsewhere. A cloud provider is used only when selected. All of it is configurable.

**To confirm.** A measurement on each platform of latency, accuracy on review speech (which is full
of identifiers), and model size, to fix the defaults. Whether the operating system's recogniser can
be reached from the daemon, or only from a packaged shell, which would add weight to choosing a
shell in D1.
