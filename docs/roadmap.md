# Roadmap

The order is: test the riskiest assumptions with four throwaway spikes, then build the code review
loop in milestones that each end in something usable.

```mermaid
flowchart LR
    s1["Spike 1<br/>navigation"] --> m1
    s2["Spike 2<br/>viewer"] --> m1
    s3["Spike 3<br/>MCP clients"] --> m1
    s4["Spike 4<br/>lifecycle"] --> m1
    m1["M1<br/>read a change"] --> m2["M2<br/>navigate and comment"]
    m2 --> m3["M3<br/>blocking reviews"]
    m3 --> m4["M4<br/>questions"]
    m2 --> m5["M5<br/>assistant and voice"]
    m4 --> m6["M6<br/>precision and packaging"]
    m5 --> m6
    m6 --> m7["M7<br/>plugins"]
```

M5 depends only on M2. It is listed after M3 and M4 because the review loop is the product, but it
can be built alongside them or moved ahead.

## Spikes

Each spike answers a question with a measurement. The code is thrown away.

### Spike 1: navigation without a language server

**Question.** Is parser-based go-to-definition accurate and fast enough to be the default, with
nothing installed?

**Method.** A Rust command-line program. It reads a repository at a commit through the object
database, parses every file with tree-sitter, builds the name index and answers definition queries.
Run it on real diffs from repositories covering Rust, TypeScript, Python, Go, C and C++, Java, C#
and PHP. The PHP sample includes both a Composer project with namespaces and older code that
uses `require`.
Sample about 200 identifiers per language from changed lines, including names that come from
libraries. Compare each answer with a language server's answer for the same position. Run it once
with and once without the cheap type hints, to see what they are worth. Two or three languages go
first, to settle the method and the cache format, and the rest of the list follows. The first
200 identifiers find the kinds of failure. The sample is then widened until it can support the
bar, which counts wrong jumps over jumps made
([code-intelligence.md](code-intelligence.md#measuring-it)). Go to implementation and find
references are measured as well. Three cases are included on purpose: the same file contents in
two packages, a change to a project file only, and an index left in the repository whose import
alias has since changed.

**Pass.** The bar in [code-intelligence.md](code-intelligence.md#measuring-it), and the indexing
budgets in [overview.md](overview.md#performance-budgets).

**Also settles.** The cache format. Whether the name index belongs in SQLite or in a purpose-built
structure. How much work the scope, type-relation and import queries are per language. The size of
a binary with all the planned grammars compiled in. A survey of which toolchains leave a usable
index or reusable build state on disk, and how long each indexer takes on a built project.

### Spike 2: viewer

**Not run as a comparison.** The owner decided both questions on 2026-12-12: the custom renderer
([D2](decisions.md#d2-code-viewer)) inside an Electron shell
([D1](decisions.md#d1-application-shell)). What follows stays as the list of what the renderer has
to do and how it is measured, in Electron's Chromium and in the browsers a second machine would
use. The CodeMirror variant is built only if the renderer misses the budgets.

**Question.** Can a web client meet the open, scroll and cold-link budgets, and which viewer
approach does it best?

**Method.** A static page fed by rows and tokens exported from spike 1, and a minimal daemon
serving the same rows over HTTP, because a static page cannot show the cost of a cold link, of
encoding the rows, or of resolving a file's names while the index is being built. The end-to-end
path is measured cold and warm, with indexing, a search and a second window running at once, and
the results record the hardware, the repository's size, the size of what was sent, memory after
indexing, and percentiles. Build the custom renderer,
and the same view in CodeMirror 6 as one read-only document with removed lines interleaved. Both
must have: the target under the pointer (found through wrapped lines, tabs, text that is not
ASCII, split view and removed lines, and kept correct while scrolling), a blurb that opens under any line, selection and copy
across off-screen rows, search in the file, wrapped lines, unified and split view. The target is
also tested on text with combining characters and text that runs right to left, with an answer
streaming in above it, and through a resize. Measure time to
paint, time to paint from a cold page load, frame times while scrolling, and frame times while
moving the pointer across code, on files of 500, 5,000 and 20,000 lines, in Chromium, Firefox and
WebKitGTK, and in Safari on macOS. Try each with a screen reader and with the keyboard alone, and note what is missing
([D15](decisions.md#d15-pointing-not-a-cursor)).

**Decides.** [D2](decisions.md#d2-code-viewer), and gives the first evidence for
[D1](decisions.md#d1-application-shell).

### Spike 3: MCP client behaviour

**Question.** Does the feedback loop work in the clients that matter, and what does waiting cost?

**Method.** A minimal MCP server with `submit_review` and `wait_for_feedback` stubs, over stdio and
streamable HTTP. In Claude Code and Codex, for each transport: find the tool-call time limit and
what happens when a call exceeds it. Check whether an agent reliably loops on the wait. Measure
tokens per hour of waiting for the loop, for a background `rvw wait` command, and for the MCP tasks
extension where the client supports it. Measure the time from a question being posted to a
waiting agent's answer arriving, and check which clients can resume an ended session from
outside ([D16](decisions.md#d16-who-answers-a-question)).

Also measure what a tool list costs in each client, since some load a tool's description only when
it is needed. And for each coding agent's client that the assistant might run through, with a
harmless test server and a made-up configuration: which tools it really has, what it loaded, how
it signed in, what it wrote to disk, and how long it took to start
([D10](decisions.md#d10-assistant-runtime)).

**Decides.** The wait length per client, transport and version, the default mechanism for long
waits, and the wording of the tool descriptions. [D6](decisions.md#d6-feedback-delivery). Which
clients qualify for the assistant.

### Spike 4: the review lifecycle on paper

*(Added after an outside review on 2026-12-11.)*

**Question.** Does the review model give exactly one outcome in every case, before a schema is
fixed around it?

**Method.** A small program that models the lifecycle and nothing else: two agents and two
windows, a revision arriving inside the undo window, an undo, a withdrawal and a close, two
reviews of one tree, a wait across several reviews, a lost response, and a restart. It is run
against the cases written out in
[review-model.md](review-model.md#two-revisions-step-by-step) and
[mcp-api.md](mcp-api.md#wait_for_feedback).

**Decides.** The stored model in [review-model.md](review-model.md#vocabulary), before M1.

## Milestones

Every milestone is tested on a clean machine with no compilers, language servers or toolchains
installed. See [zero-setup.md](zero-setup.md#keeping-it-true).

### M1: read a change

A non-blocking review, end to end.

- The daemon as an on-demand per-user service. `rvw install`, including browser pairing.
- Automatic repository registration, `get_guidelines`, `submit_review`, `get_review`, storage.
  Each operation as an MCP tool and as a command from the start, so neither interface lags.
- Responding with the review's options, *Seen* by default, so that a review can leave the queue
  ([review-model.md](review-model.md#queue-and-history)). Blocking reviews, waiting and the gate
  come in M3.
- Submitting uncommitted work with `head: "WORKTREE"`.
- The snapshot as the unit everything is built on, with the comparison optional from the first
  commit. Tree and blob diff, the row model, optional coverage advice for the agent and the degraded cases.
  Coverage and check-off carry-over are tested on a one-line item inside a large addition, a
  context file rewritten between revisions, a change that only deletes, a change of mode only, a
  rename and a binary file.
- Highlighting for the first language set, with grammars built in.
- The Markdown renderer, used from the start for what agents write (summaries and notes) and for
  Markdown files opened in the viewer.
- `rvw .` and `rvw <path>`: any directory, in a git repository or not, with no review and no
  agent. Exploring is available from the first milestone, since it is the viewer without a
  comparison.
- Curated reading lists on reviews and repositories. The reader and agents can add items.
- The web client: queue and history, reading list with priorities and notes, the code viewer in the default
  view, the file explorer with reveal. A desktop notification when a review arrives.
- The settings registry exists from the first commit, with `rvw config`, `find_settings` and
  `change_settings`, and with the change notice and its undo, since the notice is what stands in
  for a confirmation. Nothing reads a tunable constant from anywhere else. The server's
  instructions, the tool descriptions and the guidelines are served from the registry from the
  start, with `rvw guidance show`.
- The core schema and the kind interface exist from the first commit, with `code` as the only
  implementation. Before the schema is fixed, the interface is written out on paper for `question`
  and `plan`, to catch assumptions about code early.

**Done when** on a machine with no toolchains installed, an agent can submit a real 20-file change
with no configuration beyond `rvw install`, and the owner can read it faster than in their current
tool.

### M2: navigate and comment

- The target under the pointer, and the keys that act on it
  ([ui.md](ui.md#pointing-not-a-cursor)).
- The parser tier: definitions, implementations, references, peek, jump history, the ambiguity list.
- Background indexing of the whole snapshot.
- Search in the file, search in all files, and the symbols list.
- Targets in rendered Markdown, so comments can be made on a rendered document.
- The viewer tools over MCP: `get_context`, `show` and `annotate`, with location lists, tours and
  annotations in the UI. No model runs inside Review Master for this, so asking an agent you
  already use to show you around works a milestone before the built-in assistant exists.
- The location list, filled by where-used and search in all files.
- The *at* and *compared with* selectors.
- The comment blurb on `c`. Threads with anchors, intents and claims. `wait_for_feedback`,
  `reply_to_thread`, `list_reviews`.
  Agent presence in the header.
- Changes-only and split views, the file finder, the command palette.
- The remaining view commands: the whitespace, fold and wrap toggles, go to a line, and the
  signature shown when the pointer rests on a name.
- The keymap, with every action a named, rebindable command, and its defaults tested in each
  browser and on each platform.
- The settings page.

**Done when** the owner leaves comments on a non-blocking review and an agent picks them up and
replies without the owner pasting anything into chat. And when the owner, talking to an agent in
another window, asks for the files related to some part of a code base and gets a commented list
in the Review Master window that is already open.

**The shell is decided** ([D1](decisions.md#d1-application-shell)): Electron around the web client,
built with the MVP.

### M3: blocking reviews

- Check-offs and the unread counts. Response options set by the submission, with the named option
  sets and their defaults.
  Responses with the undo window, live feedback and held drafts.
- Revisions: `submit_revision`, carrying items, check-offs and threads forward by content, interdiff.
- `amend_review`, `withdraw_review`, `rvw gate`.
- Repository rubric and policy under `.review-master/`, read from the default branch. The record
  in a review's header of the rules it was submitted under.

**Done when** a change goes from submission through a request for changes to a go-ahead with the agent
waiting the whole time and no manual relay.

### M4: questions

- The `question` kind and `ask_question`.
- The attachment store.
- Whatever the core needed changing to support a second kind, changed.

**Done when** an agent in a long session asks a question through Review Master and continues on the
answer.

### M5: assistant and voice

- The provider interface, with the Anthropic and OpenAI-compatible APIs.
- Connecting the assistant: the chat panel lists what is available and you pick. Nothing is used
  before that.
- Running through a coding agent's client, for each agent that passes the checks in
  [D10](decisions.md#d10-assistant-runtime): terms, lock-down and cost. The credential made for
  one started session.
- The built-in assistant's loop, on the viewer tools from M2, plus the read tools with handles.
- Asking in place with `q`, the chat panel, view context, highlights and tours.
- Selectors: switches a person defines, whose options add text to what the assistant is asked.
- A set of test questions with known answers on a real review, to measure the correctness of
  locations and the time to the first visible action for each model.
- Voice: the speech provider interface, the per-platform defaults
  ([D11](decisions.md#d11-voice-providers)), dictation in the blurbs and the chat.

**Done when** the owner can ask where something is handled, by typing or by voice, get a list of
checked locations, and click through them faster than searching by hand. And when, on a repository
the owner has never seen, a tour and a few questions give a working picture of it faster than
reading it in an editor.

### M6: precision and packaging

- The precise tier: `rvw index attach`, automatic use of an index file that already exists, and
  the one-click offer to build one with a tool already on the machine. The live language server
  tier, if still wanted.
- Moved-block detection, suggested changes in comments.
- Signed installers and updates for the Electron shell.
- Callbacks for orchestrators.

### M7: plugins

- Declarative kinds: manifests, the standard blocks, `list_kinds`, `submit`.
- The `plan` kind, with text anchors and revisions, as the real test that the core is not tied to
  code. The `decision` kind.
- Renderer plugins and their message API, with a 3D model viewer as the first one.

## Open questions

These do not block the spikes. Each needs an answer before the milestone named.

| Question | Needed by |
| --- | --- |
| **Comments while exploring.** The proposal is that a comment made outside any review belongs to the repository, and agents pick it up from the repository's open threads ([D22](decisions.md#d22-exploring-and-reviewing-are-one-system)). Is that wanted? Until it is answered, `c` has nowhere to send a comment when there is no review. | M2 |
| **Changing code from inside.** Asking an agent for a change from the viewer and reading the result as a diff is under consideration ([D14](decisions.md#d14-changing-code-from-inside-review-master)). Is it wanted? | After M5 |
| **Where `q` goes.** The built-in assistant is a requirement ([D16](decisions.md#d16-who-answers-a-question)). Should a question blurb in a review also offer the agent that submitted the change? | M5 |
| **Plain click.** Should a plain click on a name go to its definition, as a link does, or only `Ctrl`-click and `g`? ([D15](decisions.md#d15-pointing-not-a-cursor)) | M2 |
| **Without a pointer.** Is a target set by a jump and moved with the arrow keys enough for keyboard-only use, or is it a cursor coming back by another door? Screen-reader use is unsolved and needs its own design. ([D15](decisions.md#d15-pointing-not-a-cursor)) | Spike 2 |
| **Pinning commits, and where uncommitted snapshots are kept.** Refs under `refs/review-master/` are the proposal. The alternative is copying objects into a store the daemon owns, which writes nothing to the repository but duplicates data. The outside review of 2026-12-11 recommends the daemon's own store for snapshots of uncommitted work at least: such a snapshot can hold an untracked secrets file, history now keeps it with no time limit ([D21](decisions.md#d21-a-queue-and-a-history-and-status-that-does-not-follow-git)), and `git push --mirror` sends every ref, these included. What a snapshot does with symbolic links, sparse checkouts, file modes, staged against unstaged changes and line-ending conversion is not defined either. | M1 |
| **The size of the first milestone.** The outside review found M1 and spike 1 too broad, and suggests one thin review from end to end first, with language breadth, uncommitted snapshots, automatic use of a found index and packaging staged behind what the spikes measure. The first-class language list for the release would not change. Is M1 to be cut down? | Before M1 |
| **Claude Code's terms and the lock-down.** Running the assistant through Claude Code removes provider keys from the client's environment. The terms, as the outside review read them, say a product must not restrict the client's ways of signing in. Whether the two can both hold decides whether that connection is offered ([D10](decisions.md#d10-assistant-runtime)). | M5 |
| **Other machines.** The first version is for one machine: agents elsewhere cannot reach a loopback daemon, and its links mean nothing on another computer. To keep that door open, every URL is built from one configurable base address and agents and browsers have separate credentials. Is remote review, or review of cloud agents' work, wanted soon enough to design now? | M1, for the answer; M6, for the work |
| **Language list.** Which languages are first class in the first release? The list is Rust, TypeScript and JavaScript, Python, Go, C and C++, Java, C# and PHP. The owner added C# and PHP on 2026-12-11. Are any others wanted? | Spike 1 |
| **Retention.** A history entry keeps its pinned commits for as long as it exists, and by default nothing is removed ([D21](decisions.md#d21-a-queue-and-a-history-and-status-that-does-not-follow-git)). Is a default age limit wanted? | M3 |
| **Assistant history.** Are conversations kept with the review, and for how long? | M5 |
| **Voice scope.** Dictation is planned. Is reading answers aloud wanted too? | M5 |
| **A hosting service.** Reading a pull request into a review is wanted ([D31](decisions.md#d31-a-pull-request-can-be-reviewed-and-its-description-is-the-summary)). Should a review be able to mirror its threads to a pull request, and should approvals be exportable for hosted CI? | After M6 |
| **Several reviewers.** The model assumes one human. Is that permanent? | M7 |
| **Sections of a reading list.** Sections are free-form ([D32](decisions.md#d32-the-sections-of-a-reading-list-are-free-form)), but the stored model still has fixed priorities. Is the web client built on named sections from the start, with the model changed first, or on priorities and reworked after the MVP? What happens to the things tied to priority, and does priority survive as an optional mark? | The web client |
| **Comment intents.** Comment and question boxes are plain ([D25](decisions.md#d25-one-list-of-everything-and-plain-comment-and-question-boxes)). Do intents leave the stored model as well? Is an exploration ever resolved? | Commenting |
| **The owner's items.** An item the owner added stays until the owner removes it ([D33](decisions.md#d33-an-item-the-owner-added-is-the-owners)), which is built and still proposed. May an agent rewrite the note on one? | The web client |
| **Details of the file filters.** Are the four filters combined with AND, is a path matched from the root, is Contains plain text, and what is its scope? ([D30](decisions.md#d30-four-file-filters-in-the-explorer)) | Exploring |
| **Details of the pickers.** Does search in a picker also find tags and commit ids, does the first picker's menu have None, and how is uncommitted work named in a list of branches? ([D29](decisions.md#d29-a-compact-comparison-control-that-agents-can-set)) | Exploring |
| **The summary box.** Is it open the first time a review is viewed? ([D26](decisions.md#d26-a-right-panel-that-can-be-put-away)) | The web client |
| **Keys and words still proposed.** `Shift-q`, `Shift-e` and `i`; the word "vs" in the comparison control; the names of the `assistant.inline` settings. | Commenting |
| **A pull request as a review.** Is there an `rvw pr` command, is anything written back to the pull request, are its existing comments shown, and is it part of the MVP? ([D31](decisions.md#d31-a-pull-request-can-be-reviewed-and-its-description-is-the-summary)) It is planned for after the MVP. | After the MVP |
| **Processes running as you.** A process running as the same user can act as the owner, which is a stated limit with a record kept ([overview.md](overview.md#security)). Is stating it enough? | Acceptance |
| **Details of the desktop shell.** The shell is decided ([D1](decisions.md#d1-application-shell)); how it pairs, how links reach its window and how it is installed are proposed. | The desktop shell |
