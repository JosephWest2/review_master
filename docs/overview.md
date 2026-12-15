# Overview

Review Master helps you review and explore code. Both uses share the same viewer.

- **Reviewing a change.** An agent submits a change and a reading list, and you read, comment and
  respond.
- **Exploring a code base.** Open a repository, search it and follow definitions without
  submitting a review. An agent can point out code in your window and leave notes on it.

See the [quick start](../README.md), [installation guide](zero-setup.md) and
[measurements](measurements.md). The design documents also describe ideas for later releases.
The [roadmap](roadmap.md) distinguishes those from what is available today.

## In brief

- An agent uses MCP or `rvw` to submit a snapshot and an optional comparison. You read the
  author's list, leave comments and choose from the submitted answers. The agent can wait
  for feedback as you work.
- The Rust daemon reads Git objects, computes diffs, highlights code and indexes names.
  The same client runs in the desktop window and the browser.
- You can read a commit or the working tree on its own or compare two snapshots.
  Highlighting and definition lookup work without a compiler or language server.
- Agents can show locations, guide you through a tour and annotate code. The built-in
  assistant and dictation are planned for later releases.
- Settings live in one registry. An agent can change them in conversation. The viewer
  shows a notice with an undo. A port change takes effect on the next daemon start.
- The project focuses on code. Other review types are outside its current scope
  ([D34](decisions.md#d34-project-scope)).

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
        asst["Viewer tools<br/>locations, tours and annotations"]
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
        chat["Location lists, tours and annotations"]
    end

    repo[("Git repositories on disk<br/>read through the object database")]

    a1 -->|"MCP or CLI"| api
    a2 -->|"MCP or CLI"| api
    a3 -->|"MCP or CLI"| api
    client <-->|"HTTP and event stream"| api
    git --> repo
```

### The seven ideas the design rests on

**1. Everything is a view of a snapshot, and a diff is an optional layer on it.** A snapshot is the
code at one point: a commit, or the working tree as it is now. The daemon reads file contents
straight from the repository's object database, or from disk for a working tree. It can reuse
highlighting for the same blob and language. Definition lookup also depends on the names
and paths in the snapshot. It works with no checkout and no build. A second snapshot
adds a diff to the same viewer. See [code-intelligence.md](code-intelligence.md#snapshots-and-comparisons).

**2. You and agents choose the reading list.** An agent arranges files and line ranges in
[sections it names](decisions.md#d32-the-sections-of-a-reading-list-are-free-form), with an
optional note on each item. A list can be empty. You or any agent can add to it.
The explorer marks all changes, including those outside the list. While exploring, add
an item to start a repository list or ask an agent to create one. See [review-model.md](review-model.md).

**3. Feedback is an append-only event log with a cursor.** Posted comments and delivered
responses become numbered events. An agent waits for events past its cursor and resumes
from the returned cursor after each reply or timeout. Stored state is the
source of truth and events are only notifications, so an agent that missed events can always read
the current state. See [mcp-api.md](mcp-api.md).

**4. Navigation comes in tiers.** The parser works for every review with no setup.
Hovering an ambiguous name previews the most likely definitions. An agent can
[attach a prebuilt SCIP index](code-intelligence.md#tier-1-a-precise-index)
for precise definitions, documentation and uses on the matching snapshot.
Local generation and a live language server are possible future extensions.
The [navigation measurements](measurements.md#navigation) show where the current approach works.

**5. The client is thin and read-only.** There is no editing, so the client needs little of an
editor's machinery: no parsing, no diffing, no typing. It draws rows the daemon computed. Because the client only speaks a documented
protocol, it can be replaced (for example by a native one) without touching the daemon.

**6. A location is the shared unit, for you and for agents.** A location is a file and a line range
at a snapshot. Reading-list items, comment anchors, definition results, search hits and everything
an agent says about code are all locations, shown through the same clickable lists. Agents reach
the viewer through a few tools that any of them can call: one you are talking to in another
window can open a list of files in this one, explain each location and leave notes on the code.
See [the viewer tools](mcp-api.md#show-and-annotate).

**7. The review store and the code snapshot layer work together.** The store keeps the
reading list, check-offs, threads and answers. The code layer resolves commits and maps
lines across revisions. See [extensibility.md](extensibility.md).

### Exploring and reviewing are one system

A Git repository opens in the viewer whether you are learning the code or answering a
review. Both uses start from a snapshot. You can add a comparison to either one.
A plain directory opens for exploration without a comparison.

```mermaid
flowchart LR
    explore["Exploring with rvw ."] --> snap["Code snapshot with an optional comparison"]
    code["Opening a code review"] --> snap
    code --> req["Reading list, response options and review status"]
    snap --> viewer["Code viewer"]
    req --> viewer
```

| Activity | Snapshot | Comparison | Response |
| --- | --- | --- | --- |
| Explore a repository | Yes | Optional | None |
| Read a code review | Yes | Optional | Choose from the submitted options |

**Looking is the same everywhere.** There is one viewer and it has no modes
([ui.md](ui.md#one-viewer-with-or-without-a-diff)). Highlighting, navigation, search,
location lists and annotations work the same with a review open and without
one. The tools an agent uses to drive the viewer take a repository or a review
([assistant.md](assistant.md#any-agent-can-drive-the-viewer)).

**There is one lifecycle, and it belongs to what is asked.** The statuses, the queue and the
history ([review-model.md](review-model.md#queue-and-history)) describe a request and your answer
to it. Exploring asks nothing of you, so it has no status and is never in the queue. It is not a
second lifecycle. It is the same system with no request in it. Giving it a status of its own would
add states that mean nothing.

**What a review adds to the viewer** is the submitted comparison, a reading list for each
revision and the options to answer with. While exploring, a repository can have its own
reading list with the same sections, notes and check-offs.

**Moving between the two.** Comments made outside a review belong to the repository.
Any agent working there can pick them up. The same window can open a waiting review.
See [D22](decisions.md#d22-exploring-and-reviewing-are-one-system).

### What happens when an agent submits a review

This example compares two commits. Omitting the base skips the diff.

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
    D-->>A: review id, links, warnings
    A->>H: posts the links in chat
    H->>U: opens a link
    U->>D: fetch file rows and tokens
    D-)D: index the snapshot in the background
    D-->>U: highlighted rows, then navigation answers
    H->>U: checks off an item, leaves a comment
    U->>D: save private check-off and posted comment
    D-->>A: comment on the next wait_for_feedback
```

## Is Electron the right shell?

Electron gives Review Master one window of its own. Starting the application again brings
that window forward. It asks the daemon for its address and displays the same client you
can open with `rvw open --browser`. Parsing, diffing and indexing stay in the daemon.

Bundling Chromium and Node increases the installation size and memory use. See the
[desktop measurements](measurements.md#desktop-and-browser) and [the shell decision](decisions.md#d1-application-shell).
Both the browser and the desktop window run on the same machine as the daemon.

## Decisions that need the owner

The [decision log](decisions.md) records what the owner has accepted. The MVP also
implements some proposed choices, including parser-based navigation and feedback waits.
The table summarises six choices and links to the reasoning behind each.

| | Decision | Recommendation |
| --- | --- | --- |
| [D1](decisions.md#d1-application-shell) | What the app runs in: browser tab, Electron, Tauri, or a native Rust GUI | **Decided 2026-12-12.** Electron, as a thin window around the web client the daemon serves. Part of the MVP. The client also opens in a browser. |
| [D2](decisions.md#d2-code-viewer) | How the code view is built: a custom read-only renderer or CodeMirror 6 | **Decided 2026-12-12.** The custom renderer, fed by rows the daemon computes. CodeMirror 6 remains the fallback if the renderer cannot meet the scroll and pointer budgets. |
| [D3](decisions.md#d3-navigation-without-a-language-server) | How far go-to-definition goes without a language server | Parser-based navigation is always on and needs nothing installed. Agents can attach a [prebuilt SCIP index](code-intelligence.md#tier-1-a-precise-index). Building one locally and running a language server are future options. See the [measured results](measurements.md#navigation). |
| [D4](decisions.md#d4-enforcing-a-blocking-review) | How a blocking review is enforced | The agent waits for your response. Local Git hooks can use `rvw gate` to check for a specific answer on a specific review, revision and tree. |
| [D6](decisions.md#d6-feedback-delivery) | How your decisions reach a waiting agent, and what the waiting costs | A feedback call waits up to 45 seconds by default. The cost of waiting in each client is still open. |
| [D10](decisions.md#d10-assistant-runtime) | How the built-in assistant reaches a model with as little setup as possible | Planned for a later release. You would choose from a coding agent you already use (run through its own client, on your subscription), the API key in your environment, a local model, or a pasted key. Nothing is used until you pick. The coding-agent option depends on each agent's terms. |

## Proposed stack

The MVP uses the following components. The proposals for a built-in assistant and voice
input are in [assistant.md](assistant.md) and [voice.md](voice.md).

| Layer | Implementation | Purpose |
| --- | --- | --- |
| Daemon | Rust, Tokio, Axum and Hyper | One executable runs the daemon, CLI and MCP stdio transport |
| Git | Git 2.36 or newer, `gix-object`, `gix-hash` and `gix-imara-diff` | Snapshot capture, object reads and comparisons |
| Parsing | Tree-sitter with compiled grammars | Highlighting, syntax and name resolution |
| Markdown | `pulldown-cmark` with a restricted event format | Rendered files, review text and notes. Switch to source to select code and comment. |
| MCP | JSON-RPC over stdio | `rvw mcp` and the CLI use the same operations |
| Storage | SQLite and snapshot storage | Review history, settings log and saved code |
| Settings | A registry in the daemon and a user TOML file | See [configuration.md](configuration.md) for the repository layer and overrides |
| Web client | TypeScript, SolidJS and Vite | The browser and desktop window share the same client |
| Code viewer | Custom virtualized read-only renderer | Renders visible rows from the [viewer API](viewer-api.md) |
| Shell | Electron | A single desktop window with link handoff |

## Performance budgets

These are the targets for a desktop machine and up to 50,000 files. The
[measurement report](measurements.md) gives the hardware, workload, percentiles and
missed budgets. The [roadmap](roadmap.md) covers the work beyond the MVP.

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

The client budget counts JavaScript loaded at startup. Idle memory covers the daemon
alone, after the in-memory index has been released. The next navigation request can rebuild
that index. The desktop runtime is measured separately.

## Scope

**In scope**

- Exploring any repository, at any commit or as it is on disk, by itself or compared with another
  commit, in one viewer, with no agent or review needed.
- Code reviews between two commits, submitted over MCP or the command line, including changes that
  are already merged.
- A curated reading list with free-form sections, per-item notes and a configurable rubric.
- A diff viewer that shows the whole file with changes inline, with split view as a toggle.
- A file explorer that reveals the open file.
- Syntax highlighting and go-to-definition with no checkout and no build.
- Blocking and non-blocking reviews, private check-offs, text-anchored comments and live
  delivery of posted feedback to agents.
- Location lists, tours and annotations from connected agents.

**Deliberately left out**

- Standalone questions, decisions, plans and other review types. See
  [D34](decisions.md#d34-project-scope).
- Typing code. The viewer is read-only for you. Changes are made by agents.
- Terminals, debuggers, extensions, source control operations.
- Hosting. It is a local tool. It does not replace a pull request on a hosting service.

**Designed for, built later**

- A built-in assistant that can use the same viewer tools as an external agent.
- Voice dictation for comments, assistant requests and answers.
- Reviewing a pull request: opening one as a review, with its description as the summary
  ([D31](decisions.md#d31-a-pull-request-can-be-reviewed-and-its-description-is-the-summary)).
  Review Master still hosts nothing.
- Under consideration, not a requirement: asking an agent for a change from inside Review Master
  and reading the result as a diff. See
  [assistant.md](assistant.md#under-consideration-asking-an-agent-to-change-code).

## Security

The daemon reads source code, takes input from agents and may hold a model key.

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
- **Repository code.** The parser reads files without executing them. The daemon calls
  `git` with hooks, filters and external programs turned off. The proposed live language
  server tier could run build scripts or macros, so the design makes it opt-in per repository.
- **Untrusted text.** File contents are rendered as text. Text from agents and from the assistant
  (titles, notes, replies, answers, plans) is rendered as a restricted form of markdown: no HTML, no
  remote images, and links that show where they go. The client runs under a content security policy
  that allows no remote resources.
- **Planned assistant.** It is off until it is connected, and it uses only the key, login or local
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
- **Settings.** An agent can change settings, including review policy and the rubric.
  The viewer shows who made each change and offers an undo. A review records the rules
  it was submitted under. Keys can be set but never read back.

The [viewer API](viewer-api.md) reads paths in saved review or exploration snapshots by
content id. Opening a directory and following changes on disk are explicit capture actions.
Opening a link only selects an existing snapshot. A symlink can appear in the explorer, but the
viewer refuses to open or follow it. Restricted Markdown produces text and layout events.
Links show their destinations as text and images contribute only their descriptions.
Opening a document makes no requests to those destinations. A fenced Mermaid
diagram is drawn locally in an isolated frame and displayed as a static image.

## Where each requirement is addressed

This index covers the full design, including planned features. See the
[current release](roadmap.md#current-release) for what you can use today.

| Requirement | Where |
| --- | --- |
| Submit the two commits being compared, over MCP, including merged changes and uncommitted work | [mcp-api.md](mcp-api.md#submit_review), [review-model.md](review-model.md#what-is-compared) |
| Author-defined sections for files and line ranges | [ui.md](ui.md#reading-list) |
| A concise note per file | [review-model.md](review-model.md#items) |
| Links that open the file in a unified diff, split view as a toggle | [ui.md](ui.md#code-viewer), [mcp-api.md](mcp-api.md#links) |
| Reveal the file in the explorer | [ui.md](ui.md#file-explorer) |
| Go-to-definition and highlighting with no checkout or compile, language servers optional | [code-intelligence.md](code-intelligence.md) |
| Blocking and non-blocking reviews, checking off files and changes | [review-model.md](review-model.md#modes), [review-model.md](review-model.md#check-offs) |
| Results sent back to agents as the review proceeds | [mcp-api.md](mcp-api.md#how-feedback-reaches-the-agent) |
| Comments on code that agents can act on | [review-model.md](review-model.md#threads-and-comments), [ui.md](ui.md#commenting) |
| Fast, with editing out of scope | Performance budgets and Scope, above |
| Reviewing and exploring code | [Project scope](decisions.md#d34-project-scope) |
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
