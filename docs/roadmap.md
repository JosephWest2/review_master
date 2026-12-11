# Roadmap

The order is: test the three riskiest assumptions with throwaway spikes, then build the code review
loop in milestones that each end in something usable.

```mermaid
flowchart LR
    s1["Spike 1<br/>navigation"] --> m1
    s2["Spike 2<br/>viewer"] --> m1
    s3["Spike 3<br/>MCP clients"] --> m1
    m1["M1<br/>read a change"] --> m2["M2<br/>navigate and comment"]
    m2 --> m3["M3<br/>blocking reviews"]
    m3 --> m4["M4<br/>assistant"]
    m4 --> m5["M5<br/>questions"]
    m5 --> m6["M6<br/>precision and polish"]
    m6 --> m7["M7<br/>plugins"]
```

## Spikes

Each spike answers a question with a measurement. The code is thrown away.

### Spike 1: navigation without a language server

**Question.** Is parser-based go-to-definition accurate and fast enough to be the default?

**Method.** A Rust command-line program. It reads a repository at a commit through the object
database, parses every file with tree-sitter, builds the name index and answers definition queries.
Run it on real diffs from at least three repositories covering Rust, TypeScript and Python, with a
smaller check on Go, Zig and C++. Sample about 200 identifiers per language from changed lines.
Compare each answer with a language server's answer for the same position.

**Pass.** The bar in [code-intelligence.md](code-intelligence.md#measuring-it), and the indexing
budgets in [overview.md](overview.md#performance-budgets).

**Also settles.** The cache format, and whether the name index belongs in SQLite or in a purpose-built
structure.

### Spike 2: viewer

**Question.** Can a web client meet the open and scroll budgets, and which viewer approach does it
best?

**Method.** A static page fed by rows and tokens exported from spike 1. Build the custom renderer
and the same view in CodeMirror 6. Measure time to paint and frame times on files of 500, 5,000 and
20,000 lines, in unified and split view, in Chromium, Firefox and WebKitGTK. Try selection, copy and
search in both.

**Decides.** [D2](decisions.md#d2-code-viewer), and gives the first evidence for
[D1](decisions.md#d1-application-shell).

### Spike 3: MCP client behaviour

**Question.** Does the long-poll feedback loop work in the clients that matter?

**Method.** A minimal MCP server with `submit_review` and `wait_for_feedback` stubs, over stdio and
streamable HTTP. In Claude Code and Codex, find the tool-call time limit, what happens when a call
exceeds it, whether an agent reliably loops on the wait, and whether anything better than long
polling is available in the current MCP revision.

**Decides.** The default wait timeout and the wording of the tool descriptions.
[D6](decisions.md#d6-feedback-delivery).

## Milestones

### M1: read a change

A non-blocking review, end to end.

- The daemon: automatic repository registration, `get_guidelines`, `submit_review`, `get_review`,
  storage. Started on demand by the MCP shim.
- `rvw install`, which adds the MCP server to the agent clients it finds.
- Tree and blob diff, the row model, highlighting for the first language set.
- The web client: inbox, reading list with priorities and notes, unlisted files, the code viewer in
  the default view, the file explorer with reveal.
- The kind interface exists from the first commit, with `code_change` as its only implementation.

**Done when** on a machine with no toolchains installed, an agent can submit a real 20-file change
with no configuration beyond `rvw install`, and the owner can read it faster than in their current
tool.

### M2: navigate and comment

- The parser tier: definitions, implementations, references, peek, jump history, the ambiguity list.
- The location list, filled by find-references and search.
- Background indexing of the whole snapshot.
- Threads with anchors and intents. `wait_for_feedback`, `reply_to_thread`, `list_reviews`.
- Changes-only and split views, the fuzzy file finder, the keyboard map.

**Done when** the owner leaves comments on a non-blocking review and an agent picks them up and
replies without the owner pasting anything into chat.

### M3: blocking reviews

- Marks, the gate, verdicts, live and held feedback.
- Revisions: `submit_revision`, carrying marks forward, moving threads, interdiff.
- `amend_review`, `withdraw_review`, `rvw gate`.
- Repository configuration and rubric overrides under `.review-master/`.

**Done when** a change goes from submission through requested changes to approval with the agent
waiting the whole time and no manual relay.

### M4: assistant

- The provider interface, with the Anthropic and OpenAI-compatible APIs, and automatic discovery of
  credentials. The installed-client backend, if it passes its checks
  ([D10](decisions.md#d10-assistant-runtime)).
- Voice: the speech provider interface, the per-platform defaults
  ([D11](decisions.md#d11-voice-providers)), dictation in the composer and the chat.
- The assistant loop, its read tools and show tools, and the location check.
- The chat panel, view context, highlights and tours.
- A set of test questions with known answers on a real review, to measure correctness of locations
  and time to the first visible action.

**Done when** the owner can ask where something is handled, get a list of checked locations, and
click through them faster than searching by hand.

This milestone depends only on M2. It can move ahead of M3 if exploring turns out to matter more
than gating.

### M5: questions

- The `question` kind and `ask_question`.
- The attachment store.
- Whatever the core needed changing to support a second kind, changed.

**Done when** an agent in a long session asks a question through Review Master and continues on the
answer.

### M6: precision and polish

- `attach_index` and the precise tier. The live language server tier, if still wanted.
- Moved-block detection, suggested changes in comments.
- The shell decision ([D1](decisions.md#d1-application-shell)) and packaging.
- Callbacks for orchestrators.
- Show tools over MCP, so an outside agent can offer locations and tours.

### M7: plugins

- Declarative kinds: manifests, the standard blocks, `list_kinds`, `submit`.
- The `decision` and `plan` kinds, built as declarative kinds where possible.
- Renderer plugins and their message API, with a 3D model viewer as the first one.

## Open questions

These do not block the spikes. Each needs an answer before the milestone named.

| Question | Needed by |
| --- | --- |
| **Names.** Is the command `rvw`? What is the daemon's default port? | M1 |
| **Licence.** The repository is intended to be public. Which licence? | Before publishing |
| **Uncommitted work.** Should an agent be able to submit a dirty working tree, snapshotted by the daemon, or must it always commit first? | M3 |
| **Remote agents.** An agent running on another machine has commits the local repository lacks. Fetch from a shared remote on submit, or accept a bundle? | M6 |
| **Reviewing from another machine.** Serve over a private network with the token, or stay loopback-only and rely on a tunnel? | M6 |
| **Assistant history.** Are conversations kept with the review, and for how long? | M4 |
| **Voice scope.** Dictation is planned. Is reading answers aloud wanted too? | M4 |
| **Language list.** Which languages are first class in the first release? Java is included on the owner's example. | M2 |
| **Pinning commits.** Refs under `refs/review-master/` are the proposal. The alternative is copying objects into a store the daemon owns, which writes nothing to the repository but duplicates data. | M1 |
| **Several reviewers.** The model assumes one human. Is that permanent? | M7 |
| **A hosting service.** Should a review be able to mirror its threads to a pull request? | After M6 |
| **Retention.** How long are closed reviews and their pinned commits kept? | M3 |
