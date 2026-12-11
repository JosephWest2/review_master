# The assistant

Review Master is for exploring and judging code, not writing it. The built-in assistant is a guide
for that, and it works the same whether you are in a review or just looking around a repository: you ask it a question in a chat panel, and it answers by taking you to the code. It can
open a file at exact lines, highlight ranges, put a list of places in a box for you to click
through, and explain what you are looking at.

It runs on a model provider and API key that you configure. It is separate from the coding agents
that submit reviews.

## What it is for

| You say | It does |
| --- | --- |
| "List the files related to session expiry." | Shows a list of locations, each a file and line range with a line saying why it is relevant. Clicking one opens it at those lines. |
| "Take me to where the token is validated." | Opens the file at the function and highlights it. |
| "Show me everywhere this is used." (with the cursor on a name) | Opens the references in a location list, grouped by file, with the ones inside the change first. |
| "Explain this." (with a selection) | Explains the selection, citing the definitions it depends on as clickable locations. |
| "Why did this change?" (on a hunk) | Relates the hunk to the agent's summary, the item notes and the rest of the diff. |
| "Walk me through this change." | Starts a tour: an ordered set of stops, each a location with a short narration. |
| "I'm new here. Give me a tour of this code base." | Starts a tour of the entry points and the main parts, in an order that builds understanding. |
| "What happens to a request from the moment it arrives?" | Lists the path as an ordered location list, one stop per step. |
| "Always open files in split view." | Changes the setting and shows what changed, with an undo. |
| "What calls this, and do any callers ignore the error?" | Finds the callers with the index, reads them, and lists the ones that match. |

## The location is the shared unit

The assistant is tightly joined to the viewer because both are built on the same small set of
primitives, and the assistant speaks in them instead of in prose.

**Location.** A snapshot, a path, a line range, optional columns and a label. Every place in code
that anything in Review Master refers to is a location: an item in the reading list, a thread's
anchor, a go-to-definition result, a search hit, a place the assistant mentions.

**Location list.** An ordered, optionally grouped list of locations with a title. It appears in a
panel. Selecting an entry opens it, and two keys step to the next and previous entry without
touching the panel. Find-references fills one. Search fills one. The assistant fills one. It is the
same panel in each case, so anything the assistant shows you behaves like the navigation you already
know. (It works like the quickfix list in vim.)

**Highlight.** A temporary emphasis on one or more ranges, cleared when you move on.

**Tour.** A location list where each stop has narration, shown beside the code as you step through.

Whenever the assistant refers to code, in a list or inline in its answer, it is a location and you
can click it.

### Every location is checked

A model can cite a file that does not exist or lines that are off by twenty. So the assistant does
not get to write locations freehand:

- **Its read tools return handles.** Every search hit, definition, reference and range of lines it
  reads comes back with an id. The show tools take those ids. A location built from a handle is
  right by construction, because the daemon produced it.
- **Anything else needs a quote.** When the assistant wants to point at a place it did not get from
  a tool, it must give the text it expects to find there. The daemon looks for that text at the
  stated lines. If it is there, the location is good. If it is found nearby, the location is
  corrected. If it is not found, the location is shown as *unverified* and is not a link.

A location with neither a handle nor a quote is treated as unverified. The check proves that a
location points at the text the assistant meant. It cannot prove that the text is the right answer
to your question, which is why every entry carries the assistant's reason for you to judge.

## How it works

The assistant is an agent loop inside the daemon. It has two groups of tools. The first group reads
through the same code intelligence the viewer uses. The second group drives the view.

```mermaid
flowchart LR
    you["You"] -->|"question, plus where you are"| chat["Chat panel"]
    chat --> loop["Assistant loop<br/>in the daemon"]
    loop <-->|"messages, streamed"| provider["Model provider<br/>your key"]
    loop -->|"read tools"| intel["Code intelligence<br/>index, diff, snapshot"]
    loop -->|"show tools"| check["Location check"]
    check --> view["Viewer<br/>navigate, highlight, location list, tour"]
    view --> you
```

**Read tools.** These never change anything.

| Tool | Returns |
| --- | --- |
| `get_context` | Where you are: the snapshot and what it is compared with, the review if there is one, the file, the visible lines, the selection, the name under the cursor, the current item's note |
| `list_changes` | The changed files with their priorities, notes and changed symbols. Available when there is a comparison. |
| `read` | Lines of a file at a snapshot, with line numbers |
| `outline` | The symbols in a file |
| `get_diff` | The hunks for a file. Available when there is a comparison. |
| `search` | Text or regular-expression matches in the snapshot |
| `find_definition` | The definition of a name or of the name at a position |
| `find_references` | The uses of a name |
| `related_files` | The files a file imports and the files that import it |
| `get_threads` | The comment threads on the review |

**Show tools.** These act on your view.

| Tool | Effect |
| --- | --- |
| `show_locations` | Opens a location list with a title, optional groups, and a reason per entry |
| `navigate` | Opens a location in the viewer |
| `highlight` | Highlights one or more ranges |
| `start_tour` | Opens a tour |
| `draft_comment` | Puts a comment draft in the composer at a location, marked as drafted by the assistant. You post it or discard it. |

The index does the finding and the model does the judging. "Where is this used" is answered by
`find_references` in milliseconds. The model's part is deciding which results matter and saying why.
That keeps answers fast and cheap, and it means the assistant's knowledge of the code is as current
and as exact as the viewer's.

```mermaid
sequenceDiagram
    participant H as You
    participant U as Review UI
    participant D as Assistant loop
    participant M as Model provider
    participant I as Code intelligence

    H->>U: "Show me everywhere expiry is checked"
    U->>D: message + view context
    D->>M: conversation + tools
    M-->>D: tool call: search and find_references
    D->>I: run both on the snapshot
    I-->>D: 14 matches
    D->>M: results
    M-->>D: tool call: show_locations (6 entries, with reasons)
    D->>D: check each location against the snapshot
    D-->>U: location list
    U-->>H: the list appears
    M-->>D: short answer, streamed
    D-->>U: answer text with clickable locations
```

Show tools take effect when the tool call arrives, not when the model finishes writing. The list is
on screen while the explanation is still streaming.

## Exploring a code base you do not know

The assistant needs no review. Run `rvw open` in any repository and ask.

This is where the design differs most from asking a chat model about code, or from a chat panel in
an editor. There, the answer is prose with file names in it, and you go and find the places
yourself. Here, the answer is the places:

- **A tour** of an unfamiliar repository: where it starts, what the main parts are, how they
  connect. Each stop opens the code it is about, with a few sentences beside it. You step through
  with two keys and can leave and rejoin.
- **A traced path**: "what happens when a user logs in" comes back as an ordered list of
  locations, one per step, across however many files it takes.
- **A map on demand**: "what are the main parts of this" comes back as groups of locations you can
  open, not a description you have to trust.
- **Follow-up in place**: at any stop, select something and ask about it. The answer starts from
  where you are.

It works on a code base nobody has prepared. There is no index to build first and no project to
configure, because the assistant's tools are the same parser-based navigation and search that the
viewer has out of the box. On a large repository the index fills in over the first seconds, and
the assistant can already search and read while it does.

## It knows where you are

Each message carries your view context: the review, the open file, the visible range, the selection
and the name under the cursor. "This", "here" and "this function" mean what you would expect.

Three shortcuts start a conversation with context already attached: explain the selection, ask about
the current hunk, and ask about the name under the cursor.

You can also speak to it. Holding the voice key records, and releasing it sends. See
[voice.md](voice.md).

## What it may and may not do

- **It is read-only towards your code.** It cannot change code, the repository, or anything on
  disk, with one exception: your Review Master settings, when you ask. It uses the same two tools
  as outside agents, and every change it makes is shown with an undo. See
  [configuration.md](configuration.md#who-may-change-what).
- **It does not decide for you.** It cannot mark items, resolve threads, or give a verdict. It can
  draft a comment, which you post yourself.
- **It moves your view only when you asked.** A request such as "take me to" navigates. Otherwise it
  offers locations and you choose. Every jump it makes goes into the jump history, so one key takes
  you back.
- **It has no network tools.** It cannot fetch URLs or send anything anywhere, other than the model
  calls themselves.

That last point matters for safety. The code under review and the submitting agent's notes are
untrusted text that the assistant reads, and they could contain instructions aimed at it. Read-only
tools, checked locations and no way to send data out limit what a hostile file can do to two
things:

- **A misleading answer.** The defence is that every claim comes with locations you can open.
- **A misleading comment draft.** If you post it, the coding agent receives it. So a draft is
  visibly marked as the assistant's in the composer, the mark stays on the posted comment, and the
  agent is told the comment was drafted by a model. The assistant cannot post anything itself.

Answers are rendered as a restricted form of markdown: no HTML, no images, and links only to
locations.

## Providers and keys

The aim is as little setup as a model allows. The daemon looks for a way to reach one in this order
and uses the first it finds:

1. A provider set explicitly in settings, or a key that `rvw install` found in your shell and you
   agreed to store.
2. A provider key in the daemon's environment, such as `ANTHROPIC_API_KEY` or `OPENAI_API_KEY`.
3. A local model server on its default port.

If it finds none, the chat panel shows one field to paste a key into. The key goes into the system
keyring.

The first time a provider that you did not choose is about to be used, the chat panel asks once:
"Use the Anthropic key found in your environment?" Using it sends code to a third party and spends
money, and a key in the environment may belong to a project and not to you, so one click of consent
is worth the cost. Details are in [zero-setup.md](zero-setup.md#the-assistants-key).

For those who want to choose, everything is configurable:

```toml
[assistant]
provider = "anthropic"
model = "claude-opus-5-5"
fast_model = "claude-haiku-5-5"   # optional: used for short navigation requests
```

- The provider sits behind one interface: send messages with tools, receive a stream. The first
  implementations are the Anthropic API and the OpenAI-compatible API, which also covers local model
  servers.
- A key is read by the daemon and never sent to the web client.
- Code leaves your machine only when you use the assistant, and only to the provider in use. The
  chat panel names that provider. The assistant can be turned off, globally or per repository.
- With no provider at all, everything else in Review Master works. The location list, find
  references and search do not depend on the assistant.

## The same tools for outside agents

The show tools are not private to the built-in assistant. Exposed over MCP, they let the coding
agent that made the change drive your viewer from its own session: it can answer "show me what you
did to the cache" by opening a tour in Review Master instead of pasting code into chat. A submitting
agent could also attach a tour to a review.

This is planned as a later step. It needs a rule for consent, since an outside agent should not move
your view uninvited: the proposal is that such requests arrive as an offer in the UI ("Claude Code
wants to show you 5 locations") which you accept.

## Other kinds

The assistant's read tools come from the kind being reviewed. The tools above are the ones
`code` provides. A kind added later can provide its own, and the chat panel, the location
list and the checks stay the same. See [extensibility.md](extensibility.md).

## Open points

- Whether the assistant may run through a coding agent's client that is already installed and
  logged in, which would need no key at all. It depends on each provider's terms. See
  [decisions.md](decisions.md#d10-assistant-runtime).
- Whether conversations are kept with the review, and for how long.
- How much of the review (summary, notes, changed-symbol outline) is placed in the prompt up front
  and how much is left to tools. This is a cost and latency trade-off to settle by measurement.
