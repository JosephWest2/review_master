# Overview

Review Master is a framework for a human to review what agents changed or decided. The kind of
review designed in detail here is code, and its viewer has two uses of equal standing:

- **Reviewing a change.** An agent submits a change and a reading list, and you read, comment and
  respond.
- **Exploring a code base.** You open any repository, with no agent and no diff, and find your way
  around it: by navigation that works with nothing installed, and by asking the built-in assistant
  to show you. This is meant to be a better way into unfamiliar code than opening it in an editor.

This page gives the recommended architecture and the decisions that are still open. Each section
links to the document with the detail.

## In brief

- An agent submits two commits and a prioritised reading list, over MCP or with the `rvw` command. You read the change in a
  fast, read-only viewer, comment, and choose one of the answers the agent offered. The agent
  receives your comments and your answer as they happen.
- One Rust daemon does all the work: it reads git objects directly, diffs, parses with built-in
  grammars, and indexes. The UI is a thin web client that draws what the daemon computed.
- Highlighting, go-to-definition and go-to-implementation work with nothing installed and nothing
  configured, because the viewer always shows a fixed snapshot of the code.
- A diff is a layer on that snapshot, not a separate mode. The same viewer shows any commit or the
  working tree by itself, or compared with anything else. A review is one use of it.
- A built-in assistant answers questions by navigating you to checked locations in the code. Voice
  input works in every text field.
- Every setting lives in one registry and can be changed by an agent in conversation. Changes
  apply at once, with a notice and an undo.
- Code is the first kind of review. The core is built so that questions, decisions and plugin-made
  kinds use the same loop.

## Priorities

Five things decide trade-offs throughout the design. The first four are in this order after
correctness. The fifth applies to everything agents read:

1. **Fast.** Every interaction has a budget, listed below.
2. **Out of the box.** Nothing to configure before first use: no language setup, no compiler, no
   language server. Every feature has a default that works. See [zero-setup.md](zero-setup.md).
3. **Minimal.** It is for viewing and exploring code, not editing it. The UI shows what a review
   needs and little else.
4. **Good defaults, then full configurability.** Options exist and none is required. Every setting
   can be changed by asking an agent, through the CLI or MCP, so behaviour is adjusted in
   conversation and not by hunting through menus. This reaches further than preferences: the
   answers a review can offer and the guidance agents are given are configuration too, so the
   tool can follow how people come to use it. See [configuration.md](configuration.md).
5. **Written for capable agents.** Guidance and interfaces for agents assume agents that are
   capable and trustworthy, and becoming more so. They state goals and reasons, not procedures,
   and they carry a rule only for a problem that keeps happening. Guidance written out of fear
   of unlikely mistakes ages badly and makes good agents worse. See
   [mcp-api.md](mcp-api.md#written-for-capable-agents).

## Recommended architecture

One Rust process, the daemon, owns all the data and does all the heavy work. Agents talk to it over
MCP or through the `rvw` command, which are equal ways in. The review UI is a thin client that draws what the daemon has already computed.

```mermaid
flowchart TB
    subgraph agents["Agents"]
        a1["Claude Code"]
        a2["Codex"]
        a3["Any MCP client or the rvw CLI"]
    end

    subgraph daemon["Review Master daemon: one Rust binary"]
        direction TB
        api["API layer<br/>MCP, HTTP, live event stream"]
        core["Review core<br/>reviews, items, threads, responses, event log"]
        git["Git snapshot layer<br/>object reads, tree and blob diff"]
        intel["Code intelligence<br/>tree-sitter parse, highlight, symbol index"]
        asst["Built-in assistant<br/>same viewer tools as any agent"]
        store[("SQLite<br/>review state")]
        cache[("Cache keyed by blob id<br/>tokens, symbols, diffs")]
        api --> core
        api --> asst
        asst --> intel
        core --> git
        core --> intel
        intel --> git
        core --> store
        intel --> cache
        git --> cache
    end

    subgraph client["Review UI: thin web client"]
        list["Reading list and file explorer"]
        viewer["Code viewer"]
        threads["Comments and check-offs"]
        chat["Location lists, annotations and chat"]
    end

    repo[("Git repositories on disk<br/>read through the object database")]

    a1 -->|"MCP or CLI"| api
    a2 -->|"MCP or CLI"| api
    a3 -->|"MCP or HTTP"| api
    client <-->|"HTTP and event stream"| api
    git --> repo
    intel -.->|"optional"| precise["SCIP index or language server"]
    asst -.->|"optional, the connection you chose"| provider["Model provider"]
```

### The seven ideas the design rests on

**1. Everything is a view of a snapshot, and a diff is an optional layer on it.** A snapshot is the
code at one point: a commit, or the working tree as it is now. The daemon reads file contents
straight from the repository's object database, or from disk for a working tree. Every file version
has a content id (the blob id), and everything computed from a file (its syntax tokens, its
symbols, its diff against another version) is cached under that id and never goes stale. Two
snapshots that share 99% of their files share 99% of the cached work. This is what makes
go-to-definition work with no checkout and no build. Comparing a snapshot with another one adds a
diff. Comparing it with nothing is just as valid, so exploring a code base and reviewing a change
are the same viewer. See [code-intelligence.md](code-intelligence.md#snapshots-and-comparisons).

**2. You and agents choose the reading list.** An agent lists files and line ranges at high,
medium or low priority, each with a short note. You or any agent can add to the list. The file
explorer marks all changes, including those outside the list. You can also ask for a reading
list while exploring a repository. See [review-model.md](review-model.md).

**3. Feedback is an append-only event log with a cursor.** Each comment and response is
appended as a numbered event. An agent makes one call that waits until there is something past
its cursor, so it hears about your decisions while you are still reviewing. Stored state is the
source of truth and events are only notifications, so an agent that missed events can always read
the current state. See [mcp-api.md](mcp-api.md).

**4. Navigation comes in tiers.** A parser-based tier works for every review with no setup. It is
fast, and it is honest about ambiguity: when a name has several possible definitions it shows a
ranked list instead of jumping to a guess. Two optional tiers add precision: a prebuilt index that
the agent attaches, and a live language server.

**5. The client is thin and read-only.** There is no editing, so the client needs little of an
editor's machinery: no parsing, no diffing, no typing. It draws rows the daemon computed. Because the client only speaks a documented
protocol, it can be replaced (for example by a native one) without touching the daemon.

**6. A location is the shared unit, for you and for agents.** A location is a file and a line range
at a snapshot. Reading-list items, comment anchors, definition results, search hits and everything
an agent says about code are all locations, shown through the same clickable lists. Agents reach
the viewer through a few tools that any of them can call: one you are talking to in another
window can open a commented list of files in this one, or leave notes on the code. The built-in
assistant uses the same tools. See [assistant.md](assistant.md).

**7. The review loop does not know what a diff is.** Submitting, reading in priority order, marking,
commenting and answering are implemented once, in a core that is the same for every kind of review.
Code is the first kind. Questions come next, and later kinds can be added as plugins. See
[extensibility.md](extensibility.md).

### Exploring and reviewing are one system

Opening a repository to learn it and answering an agent's review can look like two products. They
are one, made of two parts that are each optional.

```mermaid
flowchart LR
    explore["Exploring: rvw ."]
    code["A code review"]
    question["A question"]
    subgraph look["Something to look at"]
        snap["A snapshot of a repository,<br/>compared with another or with nothing"]
    end
    subgraph ask["Something asked of you"]
        req["Options, a mode, a status,<br/>a place in the queue"]
    end
    explore --> snap
    code --> snap
    code --> req
    question --> req
```

| | Something to look at | Something asked of you |
| --- | --- | --- |
| Exploring, `rvw .` | Yes | No |
| A code review | Yes | Yes |
| A question | Not needed | Yes |

**Looking is the same everywhere.** There is one viewer and it has no modes
([ui.md](ui.md#one-viewer-with-or-without-a-diff)). Highlighting, navigation, search, the
assistant, voice, location lists and annotations work the same with a review open and without
one. The tools an agent uses to drive the viewer take a repository or a review
([assistant.md](assistant.md#any-agent-can-drive-the-viewer)).

**There is one lifecycle, and it belongs to what is asked.** The statuses, the queue and the
history ([review-model.md](review-model.md#queue-and-history)) describe a request and your answer
to it. Exploring asks nothing of you, so it has no status and is never in the queue. It is not a
second lifecycle. It is the same system with no request in it. Giving it a status of its own would
add states that mean nothing.

**What a review adds to the viewer** is the submitted comparison, a reading list for each
revision and the options to answer with. While exploring, a repository can have its own
reading list with the same priorities, notes and check-offs.

**Where the two were not yet joined**, and what is proposed
([D22](decisions.md#d22-exploring-and-reviewing-are-one-system)):

- A comment made with no review open had nowhere to go. It now belongs to the repository, and any
  agent working there can pick it up.
- Opening a repository shows the reviews waiting on it, and opening one of them happens in the
  same window, on the same code.

### What happens when an agent submits a review

```mermaid
sequenceDiagram
    participant A as Agent
    participant D as Daemon
    participant G as Git object database
    participant U as Review UI
    participant H as Human

    A->>D: submit_review(repo, base, head, mode, items)
    D->>G: resolve both commits, diff the two trees
    D->>D: validate the submitted items and prepare any warnings
    D->>D: parse changed files (highlight, symbols)
    D-->>A: review id, links, warnings
    D-)D: index the rest of the snapshot in the background
    A->>H: posts the links in chat
    H->>U: opens a link
    U->>D: fetch file rows and tokens
    D-->>U: precomputed rows
    H->>U: checks off an item, leaves a comment
    U->>D: record decision and comment
    D-->>A: events, on the agent's next wait_for_feedback
```

## Is Electron the right shell?

Short answer: yes. Electron is not the fastest option, but the shell matters less than it seems in
this design, and it gives Review Master a window of its own. The owner chose it on 2026-12-12
([D1](decisions.md#d1-application-shell)).

- **What Electron costs.** It bundles Chromium and Node. That means a large install, more memory
  than a native window, and a slower cold start. Its rendering is not the problem: a well-built
  virtualized view in Chromium scrolls and paints very fast. IDEs built on it feel heavy mostly
  because of what they run (extension hosts, indexers, work on the UI thread), not because of the
  shell.
- **How Rust plugs into Electron.** Three ways: a native Node addon (for example with napi-rs), a
  separate Rust process that the app talks to over a local socket, or WebAssembly in the renderer
  for small hot loops. This design uses the separate process, and that works the same with any
  shell or with none.
- **Why the shell matters less here.** All parsing, diffing and indexing happens in the daemon and
  is cached. The UI's job is to draw rows. That keeps a web client fast in any Chromium-class
  engine.
- **The alternatives.** Tauri uses the system webview and is small and Rust-native, but on Linux
  the system webview is WebKitGTK, which has a record of slower rendering and driver-specific
  glitches. A native Rust GUI (GPUI, the framework behind Zed, is the leading candidate) gives the
  best frame times and memory, but the code viewer, comment UI and text selection would all have to
  be built by hand on a pre-1.0 framework, and a native client cannot be opened from another
  machine.

The daemon serves the web client, and the Electron shell is a thin window around it: it has no UI
of its own. So the same client opens in a browser too, which leaves the door open to reaching it
from a second machine, which the first version does not support
([roadmap.md](roadmap.md#open-questions)). The shell is part of the MVP. Full reasoning:
[decisions.md](decisions.md#d1-application-shell).

## Decisions that need the owner

Most of what is in these documents is a proposal. The exceptions are the decisions marked
accepted in [decisions.md](decisions.md). These six choices shape the most work. The first two are
now decided. Each of the others has a recommendation, and the reasoning is in
[decisions.md](decisions.md) under the same number.

| | Decision | Recommendation |
| --- | --- | --- |
| [D1](decisions.md#d1-application-shell) | What the app runs in: browser tab, Electron, Tauri, or a native Rust GUI | **Decided 2026-12-12.** Electron, as a thin window around the web client the daemon serves. Part of the MVP. The client also opens in a browser. |
| [D2](decisions.md#d2-code-viewer) | How the code view is built: a custom read-only renderer or CodeMirror 6 | **Decided 2026-12-12.** The custom renderer, fed by rows the daemon computes. CodeMirror 6 is the fallback if it misses the budgets. |
| [D3](decisions.md#d3-navigation-without-a-language-server) | How far go-to-definition goes without a language server | Parser-based navigation is always on and needs nothing installed. Precise indexes and a live language server are optional extras. The first spike measures whether the parser-based tier is good enough. |
| [D4](decisions.md#d4-enforcing-a-blocking-review) | How a blocking review is enforced | The agent waits for your response, and a `rvw gate` command gives local git hooks an exit code. It guards against agent mistakes, not against a hostile agent. |
| [D6](decisions.md#d6-feedback-delivery) | How your decisions reach a waiting agent, and what the waiting costs | A tool call that waits for events. The wait length and the cheapest mechanism per client are settled by a spike. |
| [D10](decisions.md#d10-assistant-runtime) | How the built-in assistant reaches a model with as little setup as possible | You pick, in one click, from what is available: a coding agent you already use (run through its own client, on your subscription), the API key in your environment, a local model, or a pasted key. Nothing is used until you pick. The coding-agent option depends on each agent's terms. |

## Proposed stack

| Layer | Proposal | Notes |
| --- | --- | --- |
| Daemon | Rust, async HTTP server (axum on tokio) | One binary: daemon, CLI and MCP stdio shim |
| Git access | gitoxide (`gix`) | Reads objects, diffs trees with rename tracking, diffs blobs. Falls back to the `git` binary where it lacks a feature. |
| Parsing | tree-sitter, with grammars compiled into the binary | One parse per file version serves highlighting, symbols, folding and the changed-symbol outline. Nothing to install per language. |
| Markdown | A CommonMark parser in the daemon, with source positions for every block | Rendered views of Markdown files and of everything agents write. Blocks map back to lines, so comments work on rendered text. |
| MCP | `rmcp`, the official Rust SDK | A stdio shim by default, streamable HTTP as well. Client behaviour is confirmed in a spike. |
| Storage | SQLite for review state, a blob-keyed cache for derived data | Cache format to be settled in the first spike |
| Assistant | A tool-use loop in the daemon over a provider interface, or a coding agent's own client given the same tools | A requirement of the product. You pick how it connects. Everything else works before a connection is set up. |
| Voice | A speech provider interface in the daemon | The default is chosen per platform. See [voice.md](voice.md). |
| Settings | One registry in the daemon, stored as a TOML file | The CLI, the MCP tools, the settings page and the reference are generated from it. See [configuration.md](configuration.md). |
| Web client | TypeScript, SolidJS, Vite | Decided 2026-12-12. The framework is a low-stakes choice because the code viewer is framework-independent |
| Code viewer | Custom virtualized read-only renderer | Decided 2026-12-12. See D2 |
| Shell | Electron, as a thin window around the web client | Decided 2026-12-12, and part of the MVP. See D1 |

## Performance budgets

Speed is a requirement, so it gets numbers. These are proposed targets for a repository of up to
50,000 files on a desktop machine. The spikes in [roadmap.md](roadmap.md) test them, and each
milestone keeps a benchmark for the ones it touches.

| Interaction | Budget |
| --- | --- |
| Open a file from the reading list, already prefetched | 50 ms to paint |
| Open a file cold, 5,000 lines | 150 ms to paint |
| Scroll a 20,000-line file | no frame over 16 ms |
| Mark the code under the pointer as it moves | painted in the next frame, with no request |
| Open a comment or question blurb at the pointer | painted in the next frame |
| Search in the open file, 20,000 lines | matches marked within 50 ms of a keystroke |
| Open a rendered Markdown file, 2,000 lines | 150 ms to paint |
| Open a link from a chat window, client not yet loaded | 500 ms to paint |
| Go to definition in an open file | no request: the answer arrived with the file. Navigation starts in the next frame. |
| Go to definition when the answer has to be fetched | 50 ms at the 95th percentile |
| Resolving every identifier in a 5,000-line file when it is served | 20 ms, without delaying the first paint |
| Text search across the snapshot, first results | 200 ms |
| `submit_review` returns, 20 files and 5,000 changed lines | 1 s |
| Assistant: from the model's tool call arriving to the location list on screen | 100 ms. The time before that is the provider's, and is measured per model in its milestone. |
| Background index of a 5,000-file snapshot, cold | 10 s, without blocking the UI |
| Background index of a 50,000-file snapshot, cold | 90 s, without blocking the UI |
| Daemon memory when idle | under 50 MB |
| Dictation: first partial text after you start speaking | 500 ms with a local provider |
| Setup between installing and seeing a first review | one command, `rvw install`, and no configuration |
| Client JavaScript, compressed | under 200 KB |

What these numbers leave out, so that a measurement means something: the client budget is for
what loads at first and does not count code fetched only when needed, such as the diagram
renderer. Idle memory does not count a speech model that has been loaded. Whether the name index
of a large repository can stay ready inside the idle budget is not known, and spike 1 measures
it. Background indexing is limited in how much processor it takes, and a request from the viewer
goes ahead of it.

## Scope

**In scope**

- Exploring any repository, at any commit or as it is on disk, by itself or compared with another
  commit, in one viewer, with no agent or review needed.
- Code reviews between two commits, submitted over MCP or the command line, including changes that
  are already merged.
- A prioritised reading list with per-item notes, and a shared rubric for the priorities.
- A diff viewer that shows the whole file with changes inline, with split view as a toggle.
- A file explorer that reveals the open file.
- Syntax highlighting and go-to-definition with no checkout and no build.
- Blocking and non-blocking reviews, check-offs, text-anchored comments, and delivery of all of it
  to agents as it happens.
- A built-in assistant that answers by navigating: location lists, highlights, tours, explanations.
- Voice dictation for comments, assistant requests and answers.
- A second kind of review, the question, so that questions in a long session do not get lost. It
  is also the first check that the core is not tied to code.

**Deliberately left out**

- Typing code. The viewer is read-only for you. Changes are made by agents.
- Terminals, debuggers, extensions, source control operations.
- Hosting. It is a local tool. It does not replace a pull request on a hosting service.

**Designed for, built later**

- More kinds of review: a decision the agent made, a plan or document.
- Reviewing a pull request: opening one as a review, with its description as the summary
  ([D31](decisions.md#d31-a-pull-request-can-be-reviewed-and-its-description-is-the-summary)).
  Review Master still hosts nothing.
- Plugins, so that users can add kinds, including ones with their own view such as a 3D model
  viewer. See [extensibility.md](extensibility.md#plugins).
- Under consideration, not a requirement: asking an agent for a change from inside Review Master
  and reading the result as a diff. See
  [assistant.md](assistant.md#under-consideration-asking-an-agent-to-change-code).

## Security

The daemon reads source code, takes input from agents, may hold a model key and will run plugin
views. Its defaults are conservative.

**Threat model (proposed).**

- **Web pages.** A page from any other origin, including another loopback port, cannot
  read reviews or drive the daemon. It listens only on loopback and checks the bound
  host, origin and fetch site. The shell and static files contain no private data.
  Browser operations require an exact origin and a session header. The client keeps
  the credential in origin-scoped storage and refuses redirects. Agents use a separate
  bearer token from a private file.
- **Other local users.** A private data directory and control socket protect the store
  and pairing. The launcher passes only a private file's name to the browser. Secrets
  stay out of process arguments, child environments, HTTP request lines and logs.
  Each pairing creates a revocable session with a 30-day idle limit. The store keeps
  its hash, pairing time and public session number. See
  [installation and pairing](zero-setup.md#installation-and-browser-pairing-proposed).
  One limit remains. While the daemon is down another user could bind its port and
  serve a page with access to the same origin's storage. Startup fails loudly if the
  port is occupied.
- **Processes running as you.** As with the hooks in
  [D4](decisions.md#d4-enforcing-a-blocking-review), the separation prevents mistakes.
  An agent with a shell, or any code it runs as you, can read the store and use the
  control socket to act as you. There is no security boundary against that process.
  `rvw sessions --history` shows pairing, last use, revocation or idle expiry and the
  review and revision ids of delivered responses still in the event log. The audit
  uses public session numbers. A process with write access to the store can alter it.
- **Planned access controls.** A coding client launched for the assistant will get a
  separate credential limited to that session and the assistant's tools. Repository
  access can later be restricted to listed directories.
- **No repository code runs.** The parser tier and the attached-index tier never execute anything
  from a repository. When the daemon has to call the `git` binary, it does so with hooks, filters
  and external programs turned off. The live language server tier can run repository code (build
  scripts, macros), so it is opt-in per repository.
- **Untrusted text.** File contents are rendered as text. Text from agents and from the assistant
  (titles, notes, replies, answers, plans) is rendered as a restricted form of markdown: no HTML, no
  remote images, and links that show where they go. The client runs under a content security policy
  that allows no remote resources.
- **The assistant.** It is off until it is connected, and it uses only the key, login or local
  model that was picked. Review Master does not start using a key or a login by itself: the
  assistant is off until a connection is set up, in the chat panel or as a setting. The daemon
  does not go looking for credentials. Its tools read code and drive the view, and it has no
  network tools. The one thing it can change is settings. Some settings run a tool on a
  repository's code or send code or audio to a new address, so text aimed at the assistant could
  reach those through it, and an undo does not bring back data already sent. That is the trust
  model as it stands, and how the assistant should treat those few settings is an open point
  ([D12](decisions.md#d12-settings)). A key stays in the daemon and is sent only to the address
  it was entered for. When it runs through a coding agent's client, that client is locked down
  ([assistant.md](assistant.md#through-a-coding-agents-client)). Code is sent to a
  provider only when you use the assistant. It cannot post comments. It drafts them, marked as its
  own.
- **The viewer tools.** Any agent holding the agents' token can see what you have open and show
  things in your window. That is the point of them, and such an agent already runs as you. What
  it shows is text from an agent, rendered as restricted Markdown like the rest.
- **Settings.** An agent can change any setting, including review policy and the rubric, and the change
  applies at once. This is deliberate. Every change is shown in the UI with who made it and an undo,
  and a review records the rules it was submitted under. Keys can be set but never read back.
- **Plugins.** Plugin views run in sandboxed frames on a separate origin, under a policy set by the
  daemon that is meant to block network access. No plugin code runs in the daemon. Whether a frame
  can be kept from sending data out, including by navigating itself, has to be shown by a test
  before plugins ship.

**To be specified before the daemon serves code** *(raised by an outside review, 2026-12-11)*:

- that a path can never lead outside the repository or directory that was opened, symbolic links
  included;
- how links and images in rendered Markdown are handled, so that showing a document sends nothing
  anywhere.

## Where each requirement is addressed

| Requirement | Where |
| --- | --- |
| Submit the two commits being compared, over MCP, including merged changes and uncommitted work | [mcp-api.md](mcp-api.md#submit_review), [review-model.md](review-model.md#what-is-compared) |
| High, medium and low priority on files and lines, with rules for each | [review-model.md](review-model.md#priorities-and-the-rubric) |
| A concise note per file | [review-model.md](review-model.md#items) |
| Links that open the file in a unified diff, split view as a toggle | [ui.md](ui.md#code-viewer), [mcp-api.md](mcp-api.md#links) |
| Reveal the file in the explorer | [ui.md](ui.md#file-explorer) |
| Go-to-definition and highlighting with no checkout or compile, language servers optional | [code-intelligence.md](code-intelligence.md) |
| Blocking and non-blocking reviews, checking off files and changes | [review-model.md](review-model.md#modes), [review-model.md](review-model.md#check-offs) |
| Results sent back to agents as the review proceeds | [mcp-api.md](mcp-api.md#how-feedback-reaches-the-agent) |
| Comments on code that agents can act on | [review-model.md](review-model.md#threads-and-comments), [ui.md](ui.md#commenting) |
| Fast, with editing out of scope | Performance budgets and Scope, above |
| A framework for changes or decisions, not only code | [extensibility.md](extensibility.md) |
| Posting plain questions so they do not get lost in a long session | [extensibility.md](extensibility.md#the-kinds-planned) |
| User plugins for new kinds, such as a 3D viewer or a gameplay decision | [extensibility.md](extensibility.md#plugins) |
| An integrated AI on your own provider and key, with as little setup as possible | [assistant.md](assistant.md#providers-and-keys), [zero-setup.md](zero-setup.md#connecting-the-assistant) |
| No key or login used unless you chose it; nothing searched for on disk | [zero-setup.md](zero-setup.md#connecting-the-assistant) |
| Asking an agent to change code from inside the viewer, never typing it yourself (under consideration) | [assistant.md](assistant.md#under-consideration-asking-an-agent-to-change-code) |
| The option to run the assistant through Claude Code, Codex or Antigravity on a subscription | [assistant.md](assistant.md#through-a-coding-agents-client) |
| Everything works out of the box: no language configuration, no compiler needed | [zero-setup.md](zero-setup.md) |
| Opening a directory with `rvw .`, as you would an editor | [mcp-api.md](mcp-api.md#the-command-line), [ui.md](ui.md#one-viewer-with-or-without-a-diff) |
| Detect and use an index that is already available, out of the box | [code-intelligence.md](code-intelligence.md#using-what-is-already-there) |
| Go to definition and go to implementation out of the box | [code-intelligence.md](code-intelligence.md#tier-0-the-parser) |
| Clean, minimal UI with good defaults | [ui.md](ui.md#principles) |
| No text cursor: point at code and press `c` to comment or `q` to ask the assistant, which answers at once and can move the view | [ui.md](ui.md#pointing-not-a-cursor), [assistant.md](assistant.md#asking-in-place), [decisions.md](decisions.md#d15-pointing-not-a-cursor) |
| Search in the file, search in all files, find a file by name, and a symbols list for the file | [ui.md](ui.md#finding-things) |
| The answers a review offers are set by the submission, not fixed as accept or reject. Items are checked off as read, not judged | [review-model.md](review-model.md#responding), [decisions.md](decisions.md#d18-the-submission-sets-the-response-options) |
| Any agent, including one started separately, can work with your open window: open files, post a list of places with commentary | [assistant.md](assistant.md#any-agent-can-drive-the-viewer), [decisions.md](decisions.md#d20-the-viewers-tools-are-open-to-any-agent) |
| Annotations: notes an agent leaves on sections of code, opened from a marker beside the lines | [assistant.md](assistant.md#annotations) |
| Switches you add yourself for how the built-in agent answers, each option with its own prompt (for example simple or detailed explanations) | [assistant.md](assistant.md#selectors-your-own-switches-for-how-it-answers) |
| A built-in agent, for quick questions, on the same tools, connected by wrapping a coding agent's client or with an API key | [assistant.md](assistant.md#asking-in-place), [decisions.md](decisions.md#d16-who-answers-a-question) |
| A Markdown parser and a rendered display of Markdown, built in | [code-intelligence.md](code-intelligence.md#markdown), [ui.md](ui.md#markdown) |
| The command line as a first-class interface for agents, equal to MCP | [mcp-api.md](mcp-api.md#the-command-line) |
| A queue of what is waiting for you and a history of what you have dealt with, which you can go back to | [review-model.md](review-model.md#queue-and-history), [decisions.md](decisions.md#d21-a-queue-and-a-history-and-status-that-does-not-follow-git) |
| Exploring a code base and reviewing a change as one system, not two | [overview.md](#exploring-and-reviewing-are-one-system), [decisions.md](decisions.md#d22-exploring-and-reviewing-are-one-system) |
| Built like a shell: fixed mechanisms, with option sets and the guidance given to agents configurable by the person using it | [configuration.md](configuration.md#what-agents-are-told-is-configuration-too), [decisions.md](decisions.md#d19-mechanism-in-the-core-behaviour-in-configuration) |
| Guidance and interfaces for agents that stay right as agents get better: goals and reasons, not rules written out of fear | [mcp-api.md](mcp-api.md#written-for-capable-agents), [decisions.md](decisions.md#d17-agent-facing-guidance-assumes-capable-agents) |
| Viewing and exploring a code base, not editing it | [ui.md](ui.md#one-viewer-with-or-without-a-diff) |
| Exploring an unfamiliar code base, in a way that works well with an LLM | [assistant.md](assistant.md#exploring-a-code-base-you-do-not-know) |
| The two-commit diff is not hard-coded: view any commit or checkout, compared with another or with nothing, in one viewer | [code-intelligence.md](code-intelligence.md#snapshots-and-comparisons), [decisions.md](decisions.md#d13-a-diff-is-a-layer) |
| Voice input with a good default provider per platform and full configurability | [voice.md](voice.md) |
| Every setting easy for an agent to change through the CLI or MCP, in conversation | [configuration.md](configuration.md#changing-settings-by-conversation) |
| A clean settings UI | [configuration.md](configuration.md#the-settings-page) |
| The AI lists related files in a box you click through, to exact lines | [assistant.md](assistant.md#the-location-is-the-shared-unit) |
| The AI navigates you to exact spots and highlights them, and shows usages | [assistant.md](assistant.md#how-it-works) |
