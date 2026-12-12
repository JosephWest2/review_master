# Agents in the viewer

Review Master is for exploring and judging code, not writing it. Agents help with that by showing
you things: opening a file at exact lines, highlighting ranges, putting a list of places in a box
for you to click through, leaving notes on the code, and explaining what you are looking at.

They do it through a small set of tools that the daemon offers over MCP and as `rvw` commands, and
**any agent can call them**:

- **A session you are already talking to**, in a terminal or another app, started separately from
  Review Master. You say "in my rvw window, show me the files related to the transaction system",
  and the list appears in the window you have open, with a line beside each file saying why it
  matters.
- **The agent that submitted a review**, showing you what it did.
- **The built-in assistant**, a chat inside Review Master for the quick question you do not want to
  leave the window for. It is part of the product, and it has no tool the others lack. It runs on
  a connection you set up: a coding agent's client that Review Master wraps, or an API key
  ([Providers and keys](#providers-and-keys)).

So the tools are the design, and who calls them is a choice. The first part of this document is
about the tools. The built-in assistant and how it connects to a model come after.

> A question asked with `q` goes to the built-in assistant. In a review, the blurb can also send
> it to the agent that submitted the change. That routing is a proposal. See
> [D16](decisions.md#d16-who-answers-a-question).

## What it is for

| You say | It does |
| --- | --- |
| "List the files related to session expiry." | Shows a list of locations, each a file and line range with a line saying why it is relevant. Clicking one opens it at those lines. |
| "Take me to where the token is validated." | Opens the file at the function and highlights it. |
| "Show me everywhere this is used." (pointing at a name) | Opens the references in a location list, grouped by file, with the ones inside the change first. |
| "Explain this." (with a selection) | Explains the selection, citing the definitions it depends on as clickable locations. |
| "Why did this change?" (on a hunk) | Relates the hunk to the agent's summary, the item notes and the rest of the diff. |
| "Walk me through this change." | Starts a tour: an ordered set of stops, each a location with a short narration. |
| "I'm new here. Give me a tour of this code base." | Starts a tour of the entry points and the main parts, in an order that builds understanding. |
| "What happens to a request from the moment it arrives?" | Lists the path as an ordered location list, one stop per step. |
| "Always open files in split view." | Changes the setting and shows what changed, with an undo. |
| "What calls this, and do any callers ignore the error?" | Finds the callers with the index, reads them, and lists the ones that match. |

## Any agent can drive the viewer

The viewer tools are part of the MCP server that `rvw install` gives every agent client, and they
are also commands (`rvw context`, `rvw show`, `rvw annotate`) for an agent that works through a
shell. Either way there is nothing to set up. You start Review Master and your agent separately, and the agent can reach
the window.

- **Which window.** A call names a repository or a review. It acts on the window showing it that
  you used most recently. If none is open, it opens one, as a link would. *(Proposed.)*
  `get_context` also returns a handle for the window it described and what that window was
  showing. A `show` or `annotate` that passes the handle acts on that window, even if you have
  since used another. If the window has moved to a different snapshot, the places are checked
  against what it shows now. Without a handle, the most recent window is used, as before.
- **It acts at once.** The list appears, or the place opens. There is nothing to approve: an agent
  you are talking to is doing what you said. Two things keep that from being disruptive. A list
  opens in its panel and does not move the code. And anything that does move your view goes into
  the jump history, so one key takes you back. A setting turns moves from outside agents into a
  notice to click, for anyone who prefers that.
- **It can set what you can set.** What the window shows is the owner's to set and an agent's
  too, while the owner is looking: which snapshot, what it is compared with, and the explorer's
  [file filters](ui.md#filters). All three go through `show`
  ([mcp-api.md](mcp-api.md#show-and-annotate)).
- **It can see where you are.** `get_context` returns the file, the visible lines, the selection
  and the target, so "explain this", said to an agent in another window, means the code your
  pointer is on.
- **Its locations are checked.** An outside agent names paths and lines from its own reading of
  the code, which may be at a different state from the snapshot in your window. So it sends the
  text it expects to find, and the daemon checks it, as described under
  [Every location is checked](#every-location-is-checked).
- **Everything shown says who showed it.** A list, a tour and an annotation each carry the name of
  the agent and session they came from.

The tool list stays short. An outside agent gets three viewer tools: `get_context`, `show` and
`annotate`. The tools that read code at a snapshot (search, definitions, references) are a
separate set. It is on for the built-in assistant, which has no other way to read, and off by
default for outside agents, which have their own and pay in context for every tool in their list.
Turning it on is a setting, and it is worth it for an agent that has no checkout of the commit you
are looking at.

## Annotations

An annotation is a note an agent leaves on a range of code. It shows as a small marker in the
margin beside the lines. Resting the pointer on the marker shows the first line of the note.
Clicking it opens the whole note under the code, in the same kind of blurb a comment uses.

A location list says "look here, and here". An annotation stays on the code and is there when you
get to it. That suits explanation: "this is where the retry budget is enforced", "this branch only
runs for accounts made before 2024", "this looks wrong and is deliberate, because of the lock
order".

- **They come in named sets.** An agent asked to explain the transaction system leaves a set
  called that. The right panel lists the sets on the open file. A set can be hidden, stepped
  through like a location list, or cleared. `n` shows and hides all annotations.
- **The text is Markdown**, rendered like everything else agents write.
- **They are anchored like comments**: to a snapshot, a path, a line range and the quoted text.
  When the code moves, an annotation moves with its text. When the text is gone, it is shown as
  out of date.
- **They are kept by the daemon**, not written into the repository. A set lasts until it is
  cleared. Annotations made on a review stay with the review.
- **They are from an agent to you.** An annotation is not a comment and starts no thread. With the
  pointer on an annotated range, `c` comments on it and `q` asks a follow-up, with the annotation
  attached.
- **An item's note in a review is drawn and anchored the same way**, and is written when the review
  is submitted. It differs in how long it lasts: a note belongs to its review, cannot be cleared
  like a set, and stays with the review in the history. An agent can add annotations to its own
  review afterwards, for example in answer to a question.
- **A list or a tour can leave its reasons behind** as annotations, so the explanation is still
  there after the list is closed. *(Proposed.)*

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

- **Read tools return handles.** Every search hit, definition, reference and range of lines an
  agent reads through them comes back with an id. `show` and `annotate` take those ids. A location built from a handle is
  right by construction, because the daemon produced it. A handle names one state of the snapshot.
  When a working tree has changed since, the location is carried forward by its text and shown as
  moved or gone if the text is no longer there.
- **Anything else needs a quote.** When the assistant wants to point at a place it did not get from
  a tool, it must give the text it expects to find there. The daemon looks for that text at the
  stated lines. If it is there, the location is good. If it is found once nearby, the location is
  corrected. If it is not found, or is found in several places, the location is shown as
  *unverified* and is not a link. A short quote that occurs many times proves nothing, so a longer
  one is worth sending.

A location with neither a handle nor a quote is treated as unverified. The check proves that a
location points at the text the assistant meant. It cannot prove that the text is the right answer
to your question, which is why every entry carries the assistant's reason for you to judge.

## How it works

There are two groups of tools. The viewer tools act on your window. The read tools go through the
same code intelligence the viewer uses.

```mermaid
flowchart LR
    you["You"] -->|"ask, in its own chat"| ext["An agent you already use<br/>or the one that submitted a review"]
    you -->|"ask, in the chat panel or with q"| loop["Built-in assistant"]
    ext -->|"MCP or CLI"| tools["Viewer tools<br/>get_context, show, annotate"]
    loop --> tools
    loop -->|"read tools"| intel["Code intelligence<br/>index, diff, snapshot"]
    tools --> check["Location check"]
    check --> view["Your window<br/>open, highlight, list, tour, annotations"]
    view --> you
```

**Viewer tools.** Offered to every agent.

| Tool | Does |
| --- | --- |
| `get_context` | Returns where you are: the snapshot and what it is compared with, the review if there is one, the file, the visible lines, the selection, the target (the code under the pointer), the current item's note |
| `show` | Shows one or more places. One location is opened and highlighted. Several open a location list, with a title, optional groups and a reason for each. Given narration and an order, the list is a tour. It also sets what the window shows: the snapshot, what it is compared with, and the explorer's file filters. |
| `annotate` | Leaves notes on ranges of code, as a named set. Also clears a set the same agent made. |

**Read tools.** These never change anything. They are on for the built-in assistant and can be
turned on for outside agents.

| Tool | Returns |
| --- | --- |
| `list_files` | The files and directories at a snapshot, under a path or matching a pattern. Where an assistant starts in a repository it has never seen. |
| `list_changes` | The changed files with their priorities, notes and changed symbols. Available when there is a comparison. |
| `read` | Lines of a file at a snapshot, with line numbers |
| `outline` | The symbols in a file |
| `get_diff` | The hunks for a file. Available when there is a comparison. |
| `search` | Text or regular-expression matches in the snapshot |
| `find_definition` | The definition of a name or of the name at a position |
| `find_references` | The uses of a name |
| `related_files` | The files a file imports and the files that import it |
| `get_threads` | The comment threads on the review |

**For the built-in assistant only.** `draft_comment` puts a comment draft in a comment blurb at a
location, marked as drafted by the assistant. You post it or discard it. An outside agent has no
need of it: it answers in threads with `reply_to_thread`.

The index does the finding and the model does the judging. "Where is this used" is answered by
`find_references` in milliseconds. The model's part is deciding which results matter and saying why.
That keeps answers fast and cheap, and it means the assistant's knowledge of the code is as current
and as exact as the viewer's.

```mermaid
sequenceDiagram
    participant H as You
    participant U as Review UI
    participant D as Built-in assistant
    participant M as Model provider
    participant I as Code intelligence

    H->>U: "Show me everywhere expiry is checked"
    U->>D: message + view context
    D->>M: conversation + tools
    M-->>D: tool call: search and find_references
    D->>I: run both on the snapshot
    I-->>D: 14 matches
    D->>M: results
    M-->>D: tool call: show (6 places, with reasons)
    D->>D: check each location against the snapshot
    D-->>U: location list
    U-->>H: the list appears
    M-->>D: short answer, streamed
    D-->>U: answer text with clickable locations
```

The diagram shows the built-in assistant. An outside agent is the same from `show` onwards: its
client makes the call, the daemon checks the locations, and the list appears.

A viewer tool takes effect when the call arrives, not when the model finishes writing. The list
is on screen while the explanation is still streaming.

## Exploring a code base you do not know

The assistant needs no review. Run `rvw .` in any project directory and ask.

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
and the target. The target is the code under the mouse pointer: the token, its line and the
function or type around it ([ui.md](ui.md#pointing-not-a-cursor)). "This", "here" and "this
function" mean what you would expect.

You can also speak to it. Holding the voice key records, and releasing it sends. See
[voice.md](voice.md).

## Asking in place

The quickest way to ask is at the code. Point at something, or select it, and press `q`. A question
blurb opens over the code beside the line, and what you type or say is sent as soon as you press `Enter`. An empty
question asks for an explanation of the target.

The answer is written into the blurb. It comes from the same assistant, with the same read and show
tools, so it can also act: scroll to the place it is talking about, highlight a range, open a
location list, start a tour. Asking is a request, so the rule under
[What the built-in assistant may and may not do](#what-the-built-in-assistant-may-and-may-not-do) is met: it moves your view because you
asked.

Three points keep this from being confused with commenting:

- **It is answered now, by the built-in assistant.** A comment (`c`) goes to the agent that
  submitted the review, with your other feedback, and is answered when that agent reads it.
- **It is private.** A question and its answer are not a thread. They are not stored in the review,
  they produce no events, and they are not delivered to the submitting agent. (Where the
  conversation is stored, and for how long, is an [open point](#open-points).)
- **It can become a comment.** One action turns an exchange into a comment draft. Text the
  assistant wrote keeps its mark as drafted by the assistant, as any draft of its does.

A question asked in place and the chat panel are one conversation. The blurb is the short way in.
The panel shows the whole history, with a link from each question back to where it was asked.

Asking in place does not change what the assistant may do. It is still read-only towards your code,
and whether an agent started from the viewer may change code is a separate question
([D14](decisions.md#d14-changing-code-from-inside-review-master)).

## Selectors: your own switches for how it answers

People want different kinds of answer at different times: a two-line summary while skimming, the
full detail when something matters. What the useful kinds are differs from person to person and
will change as models do. So this is not a fixed feature. It is a thing you can add.

A **selector** is a named choice that you define, shown in the chat panel as a drop-down list of
its options. A list is used whatever the number of options, since a selector is a list and not a
switch. A
question box has no controls of its own and follows the panel or its own defaults
([D28](decisions.md#d28-model-effort-and-selectors-are-set-in-the-assistant-panel)). Each of its
options carries a piece of prompt. Whichever option is selected, its
prompt goes to the built-in assistant with every question you ask.

```toml
[assistant.selectors.explanation]
label = "Explanation"
default = "detailed"
options = [
  { id = "simple", label = "Simple", prompt = "Explain at a very high level. Keep it concise." },
  { id = "detailed", label = "Detailed", prompt = "" },
]
```

That is the owner's example: a level of explanation. It has two options here, and a real one may
well have more. The second option's prompt
is empty, which is allowed. It means "say nothing extra", and with models as wordy as they are
now, that may be all a detailed setting needs.

- **It is free-form.** A selector is a name, some options, and text for each. It could be the
  level of detail, the reader it should write for, the language to answer in, or whether to point
  out risks. Review Master does not know or care what a selector means.
- **None exist by default.** You add one when you want it, by asking an agent ("add a selector for
  explanation level, simple and detailed") or by editing the settings. The example above is in the
  documentation, ready to copy.
- **Any number can be added**, and their prompts are sent together.
- **The choice sticks.** It is remembered until you change it, and a change applies from your
  next question. An answer already given can be asked again under the new choice in one action.
  *(Proposed.)*
- **Each option is a command**, so it is in the palette and can be given a key.
- **Outside agents can see the choices.** *(Proposed.)* `get_context` includes the selected
  options and their prompts, so an agent you are talking to in another window can follow them if
  it wishes. Nothing makes it.

The name "selector" is a working name. The owner has not settled what to call this.

## What the built-in assistant may and may not do

- **It is read-only towards your code.** It cannot change code, the repository, or anything on
  disk, with one exception: your Review Master settings, when you ask. It uses the same two tools
  as outside agents, and every change it makes is shown with an undo. See
  [configuration.md](configuration.md#who-may-change-what).
- **It does not decide for you.** It cannot check items off, resolve threads, or respond to a review. It can
  draft a comment, which you post yourself.
- **It moves your view only when you asked.** A request such as "take me to" navigates. Otherwise it
  offers locations and you choose. Every jump it makes goes into the jump history, so one key takes
  you back.
- **It has no network tools.** It cannot fetch URLs or send anything anywhere, other than the model
  calls themselves.

That last point matters for safety. The code under review and the submitting agent's notes are
untrusted text that the assistant reads, and they could contain instructions aimed at it. Read-only
tools, checked locations and no way to send data out limit what a hostile file can do to three
things:

- **A misleading answer.** The defence is that every claim comes with locations you can open.
- **A misleading comment draft.** If you post it, the coding agent receives it. So a draft is
  visibly marked as the assistant's in the comment blurb, the mark stays on the posted comment, and the
  agent is told the comment was drafted by a model. The assistant cannot post anything itself.
- **A changed setting.** The assistant can change settings, so text aimed at it could ask for a
  change. Most settings only alter how things look, and every change shows a notice with an
  undo. A few do more: they let a tool run code from the repository (building an index
  automatically, a live language server) or send code or audio somewhere new (a provider, an
  address). How the assistant should handle those few is an open point, recorded in
  [D12](decisions.md#d12-settings).

Answers are rendered as a restricted form of markdown: no HTML, no images, and links only to
locations.

## Providers and keys

The assistant is off until you connect it. The first time you open the chat panel it lists the ways
to connect that are available on this machine, and you pick one:

| Choice | Offered when | What it uses |
| --- | --- | --- |
| **A coding agent you already use** (Claude Code, Codex, Antigravity) | Its command is installed | That agent's own command-line client, run by Review Master. It uses the login and the subscription you already have with it. No key. |
| **The key in your environment** | `ANTHROPIC_API_KEY` or `OPENAI_API_KEY` is set | That key, with the provider's API directly |
| **A local model** | A local model server answers on its default port | That server. Nothing leaves the machine when the model itself runs there. Some local servers can also pass requests to hosted models, so the panel shows which model is in use. |
| **Paste a key** | Always | A key you enter, kept in the system keyring |

Nothing is used until a connection is set up. The list comes from three quick checks: whether
those two environment variables are set, whether the agent commands are installed, and whether a
local model server answers. The details are in [zero-setup.md](zero-setup.md#connecting-the-assistant).

Everything is configurable afterwards:

```toml
[assistant]
provider = "anthropic"
model = "claude-opus-5-5"
effort = "high"                   # where the connection has such a setting
fast_model = "claude-haiku-5-5"   # optional: used for short navigation requests
inline = "panel"                  # question boxes use what the panel is set to (the default)

# Only read when inline = "own": what question boxes use instead.
[assistant.inline_defaults]
model = "claude-haiku-5-5"
effort = "low"
selectors = { explanation = "simple" }
```

The model, the effort and the selectors can be changed in the chat panel, beside the message box.
A change there is a change to these settings, so it is remembered. A question box has no controls:
with `inline = "panel"` it uses whatever the panel is set to, and with `inline = "own"` it uses
`inline_defaults`
([D28](decisions.md#d28-model-effort-and-selectors-are-set-in-the-assistant-panel)).

- A key is held by the daemon and never sent to the web client.
- Code leaves your machine only when you use the assistant, and only to the connection in use.
  The chat panel names it. The assistant can be turned off, globally or per repository.
- With no provider at all, everything else in Review Master works. The location list, find
  references and search do not depend on the assistant.

### Two ways to run it

**With a key or a local model: a loop in the daemon.** The daemon talks to the provider's API
itself, behind one interface: send messages with tools, receive a stream. The first implementations
are the Anthropic API and the OpenAI-compatible API, which also covers local model servers. This is
the fastest path, because the loop and the code index share a process.

### Through a coding agent's client

**With a coding agent you already use: the agent's own client runs the loop.** Review Master starts
the agent's command-line client in its non-interactive mode and gives it the assistant's tools over
MCP. The client supplies the model, the login and the conversation loop. Review Master supplies the
tools and the view. What it tells the client is short: what the person asked, where they are, and
what the tools are for. It does not wrap the agent in rules
([D17](decisions.md#d17-agent-facing-guidance-assumes-capable-agents)).

What stays the same: the tools are served by the daemon, so read tools return the same handles,
every location is checked the same way, and a show tool acts the moment the client calls it.

What differs:

- **It is slower to start.** A process is launched, and the client adds its own instructions to
  every request, so the first answer takes longer and uses more of your allowance.
- **It uses your subscription's limits**, shared with your normal use of that agent.
- **Less control.** The model, the way context is managed, and how output streams are the
  client's.
- **It has to be locked down.** A coding agent's client can edit files and run commands, and by
  default it loads whatever its user has configured. Run as the assistant, it gets Review
  Master's tools and nothing else. For each client, and each version of it, that means:
  - its built-in tools are off: file edits, the shell, the web, browser and computer control;
  - nothing from the user's own configuration is loaded: MCP servers, hooks, skills,
    instruction files;
  - it is started in an empty directory, not in your repository;
  - provider keys are removed from its environment;
  - it keeps no session file, or keeps it only where Review Master put it;
  - it reaches the daemon with a credential made for that one session, which opens the
    assistant's tools and nothing else.

  A client that cannot be restricted in all of these ways is not offered. The three clients
  differ in how much of this their options allow, and what was found for each installed version
  is recorded in [D10](decisions.md#d10-assistant-runtime). That an option exists does not show
  that the client is isolated, so each client and version is tested before it is offered: which
  tools it really has, what it loaded, how it signed in, and what it wrote to disk. This list is
  the main risk to the option.

It is more machinery than the job needs. It is offered because many people would sooner use the
subscription they already pay for than set up an API key, and for most questions it is good enough.

## Under consideration: asking an agent to change code

This is **not a requirement**. It is recorded because running a coding agent's client from inside
Review Master, which the assistant can already do, makes it possible, and because the design should
not rule it out. Review and exploration come first.

**The idea.** You never type a change yourself, but you can ask for one from where you are reading.
Select a struct and say "make this a class", or comment on a line and have the fix made, without
going back to a terminal.

**How it would fit.** The assistant described above stays a guide: read-only, locked down. A change
is handed to a second role, a **worker**, which is a coding agent's client run with its own tools
on, in the working tree. The two are kept apart on purpose:

| | Guide | Worker |
| --- | --- | --- |
| What it is | The built-in assistant | A coding agent's own client (Claude Code, Codex, Antigravity) |
| Its tools | Review Master's read and viewer tools only | The agent's own: edit files, run commands |
| Where it runs | Outside the repository | In the working tree, or a worktree for a branch |
| What it changes | Nothing | Files on disk |
| What it needs | Any of the ways to connect | A coding agent's client. A bare API key is not enough. |

**The loop closes inside Review Master.** What the worker changes comes back the way everything
else does: as a diff. The daemon takes a snapshot when the request is made, and the result is the
working tree compared with that snapshot, in the same viewer. You accept it or ask again. Nothing
about reading the result is new.

```mermaid
sequenceDiagram
    participant H as You
    participant U as Review UI
    participant D as Daemon
    participant W as Worker: a coding agent's client

    H->>U: selects code, asks for a change
    U->>D: the request, with the location and the quoted code
    D->>D: snapshot the working tree
    D->>W: start, or message, a session with the request
    W->>W: edits files, runs tests
    W-->>D: done, with a summary
    D-->>U: the working tree compared with the snapshot
    U-->>H: the change, as a diff to read
    H->>U: accepts, or asks again
```

**It also answers a gap in reviews.** Today a comment waits for an agent that is listening. With
this, a comment on a review where no agent is listening could offer "start an agent on this", and
the result would arrive as the next revision.

**What would have to be settled first.**

- **Permissions.** A worker is a full coding agent. Whose rules govern what it may run: the
  agent's own permission settings, or something Review Master adds?
- **Where it works.** Changing the working tree in place is simple and can collide with an agent
  already working there. A separate worktree is safer and more to manage.
- **Undo.** The snapshot shows exactly what changed. Restoring it would mean Review Master writing
  to your files, which it otherwise never does.
- **Scope.** Small requests made from a selection are a natural fit. Long tasks are what the
  agent's own interface is for, and Review Master should not grow into a second one.
- **Terms.** The same per-agent question as for the assistant, in
  [decisions.md](decisions.md#d10-assistant-runtime).

**What keeps the door open at no cost.** The part of the daemon that runs an agent's client is
built as a general session (start, send a message with context, receive events, stop) with a stated
set of permissions, not as something that can only be read-only. Requests carry the same location
context the assistant already gets. The daemon can already snapshot a working tree.

See [decisions.md](decisions.md#d14-changing-code-from-inside-review-master).

## Other kinds

The assistant's read tools come from the kind being reviewed. The tools above are the ones
`code` provides. A kind added later can provide its own, and the chat panel, the location
list and the checks stay the same. See [extensibility.md](extensibility.md).

## Open points

- For each coding agent, whether its terms allow another tool to run its client this way, and
  whether its own tools can be reliably switched off. See
  [decisions.md](decisions.md#d10-assistant-runtime).
- Whether conversations are kept with the review, and for how long.
- How much of the review (summary, notes, changed-symbol outline) is placed in the prompt up front
  and how much is left to tools. This is a cost and latency trade-off to settle by measurement.
