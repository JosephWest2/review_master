# Extensibility: kinds of review

Code is the first and most important thing to review, but it is not the only thing an agent
produces that needs a human. An agent also asks questions, makes design decisions, writes plans, and
produces things that are not text at all: images, 3D models, a build to play.

This document describes how Review Master is structured so that new kinds of review can be added,
first by the project and later by users as plugins. Only the code kind is built first. The structure
is decided now because it is cheap to build in from the start and expensive to add afterwards.

## One loop, many kinds

Every review, whatever it is about, follows the same loop:

1. An agent submits something and says whether it will wait.
2. It appears in your queue.
3. You look at it, in a view suited to what it is.
4. You respond: comments anchored to parts of it, and one of the answers the review offers.
5. The response flows back to the agent as events.

The **review core** implements that loop and nothing else. It stores reviews, items, check-offs, threads,
options, responses and events, and delivers feedback. It does not know what a diff is.

A **kind** supplies everything specific to one type of subject.

Kinds are one of two ways the tool bends. The other is configuration: the option sets a review
can offer and everything agents are told are data that a person can change, with no plugin
([configuration.md](configuration.md#what-agents-are-told-is-configuration-too)).

```mermaid
flowchart TB
    subgraph core["Review core: the same for every kind"]
        inbox["Queue and history"]
        loop["Modes, check-offs, threads, options, responses"]
        events["Event log and delivery to agents"]
        store["Storage and attachments"]
    end

    subgraph kinds["Kinds"]
        k1["code<br/>built in, first"]
        k2["question<br/>built in, second"]
        k3["decision, plan<br/>built in, later"]
        k4["Declarative plugin<br/>a manifest, no code"]
        k5["Renderer plugin<br/>a sandboxed web view"]
    end

    k1 --> core
    k2 --> core
    k3 --> core
    k4 --> core
    k5 --> core
```

### What a kind defines

| A kind defines | `code` | `question` |
| --- | --- | --- |
| **Payload**: what the agent submits | Repository, head, and an optional base and compare mode | The question text, its options, optional context |
| **Item target**: what a reading-list item points at | A file and line ranges | Nothing; a question has no items |
| **Anchor**: what a comment attaches to | Side, path, lines, columns | The question as a whole. A span of its text, later. |
| **Default options**: the answers offered when a submission names none | *Approve* and *Request changes* when blocking, *Seen* when not | One option, *Answer*. Your note is the answer. |
| **Coverage advice** | Can warn the submitting agent about changes outside the list | None |
| **Carry-forward**: what survives a new revision | Items, check-offs and threads, by content | Not applicable |
| **Renderer**: how you see it | The code viewer | Text, choices, an answer box |
| **Agent guidance**: when and how to use it | The priority rubric | When to ask instead of deciding |
| **Assistant tools**: what the built-in assistant can read | Files, diffs, definitions, references | The question and its context |

The table rows are the interface the core calls a kind through. In full, a kind provides:

- schemas for its payload, its item targets and its anchors, and for any data a response carries
  besides the chosen option;
- validation and preparation of a submission, such as resolving commits and computing the diff,
  followed by pinning once the store has saved the revision;
- validation of the supplied items and assignment of stable ids, also for repository lists;
- the default options, for a submission that names none;
- carry-forward of items, check-offs and threads to a new revision;
- a text summary for any anchor, so that an agent can read a comment's position without the view;
- clean-up when a review is removed from the history (for code: removing pinned refs);
- its renderer, its agent guidance, and its tools for the built-in assistant.

The renderer has one duty towards the core besides drawing: it reports the **target**, which is
whatever is under the mouse pointer or selected, as an anchor of its kind. The core's comment and
question keys act on that anchor, so pointing and pressing `c` or `q` works the same way on a
line of code, a span of a question's text or, later, a part of a 3D scene
([decisions.md](decisions.md#d15-pointing-not-a-cursor)).

### The core schema

What the core stores is the same for every kind. It has no column that mentions a file, a line or a
commit.

```mermaid
erDiagram
    SCOPE ||--o| READING_LIST : has
    READING_LIST |o--o{ ITEM : lists
    REVIEW ||--|{ REVISION : has
    REVISION |o--o{ ITEM : lists
    REVIEW ||--o{ THREAD : has
    REVIEW ||--o{ EVENT : emits
    REVISION ||--|{ OPTION : offers
    REVISION ||--o| RESPONSE : "answered by"
    ITEM ||--o| CHECK_OFF : receives
    THREAD ||--|{ COMMENT : contains
    REVIEW ||--o{ ATTACHMENT : references

    REVIEW {
        string id
        string kind
        string scope "usually a repository"
        string mode "blocking or non_blocking"
        string status "pending, responded, withdrawn, closed"
        string title
        string summary
        string agent
        string session
        string follows "an earlier review, optional"
    }
    REVISION {
        int number
        json payload "validated by the kind"
        json rules "the policy in force"
    }
    ITEM {
        string id "the same in every revision"
        string priority
        string added_by
        string note
        json target "validated by the kind"
    }
    CHECK_OFF {
        string at
        bool carried
    }
    OPTION {
        string id
        string label
        string detail "optional"
        bool go_ahead
    }
    THREAD {
        string scope "set when there is no review"
        int revision "the revision it was made on"
        string intent
        string state
        string claimed_by
        string anchor_summary
        string anchor_quote "optional"
        json anchor_data "validated by the kind"
    }
    RESPONSE {
        string option "chosen from those offered"
        string note "optional"
        json data "optional, validated by the kind"
        string state "held, delivered or unsent"
    }
    EVENT {
        int seq "one sequence for the whole daemon"
        string scope
        string type
        json data
    }
```

**Scope** is what a review belongs to, which the queue and the history group by and policy is looked up for. It is
usually a repository, and every submission names one, a question included.

**Status** is the core's and has four values for every kind: `pending` (waiting for you, in the
queue), and `responded`, `withdrawn` and `closed` (in the history). What you answered is the **option** you chose, from
the set the submission offered. The core does not know what an option means, except whether it
is a go-ahead: that the revision answered may land as it is. Accept and reject are one set of options, not a built-in. The full
table of transitions is in [review-model.md](review-model.md#status).

**Events** have one envelope. Anything positional is an anchor with a text summary and kind-defined
data:

```json
{
  "seq": 2210,
  "type": "response.set",
  "review": "rv_81c2",
  "kind": "question",
  "by": "human",
  "revision": 1,
  "option": { "id": "stream", "label": "Stream", "go_ahead": false },
  "note": "Stream, but cap the export at a million rows."
}
```

So an agent waits for the answer to a question with the same `wait_for_feedback` call it uses for a
code review, and can wait on both at once.

### Trying the store interface on two other kinds

Each kind supplies its own option sets and schemas. The store checks item ids and priorities,
the review being followed, addressed threads and option names before asking the kind to prepare
anything. The kind resolves the subject in `prepare`. In `prepare_items` it validates targets,
assigns ids and reports changes. The slice has exactly the items supplied or carried forward.
A standalone list has a scope and no revision. For additions, `ItemSource::Addition` gives
the kind the existing items so it can avoid their ids. For an explicit new revision list,
the kind first maps reader additions to the new subject. It then checks the combined list
and returns coverage advice for the caller's receipt. Shared views omit that advice.
It also validates anchors and response data. The store calls `options` on its worker and
`validate_response` inside the write transaction. Both must be cheap and avoid repository access.
Guidance and rendering belong at the edges.

Preparation and anchor mapping run outside the store thread with no transaction open. They may
read the repository and write content-addressed objects. The store can discard their results
without cleanup. It reserves a fresh review id separately, so even a rolled-back submission
leaves a gap. A short transaction checks that the review is still open and that the revision,
mode, amendments and set of anchors still match what the kind used. An append during preparation
requires mapping an inherited list again. An explicit replacement instead fails as stale.
The core checks the latest repository list event before committing an addition or replacement.

After committing, the store calls `pin` with the scope, review id and revision. This is where
a kind can name resources after a review. After a removal commits, `cleanup` releases the review's
resources even if pinning never started. Both operations must tolerate repeats and partial work.
The transaction records the work before either callback runs, so a crash leaves it recoverable.

A failure or timeout returns the committed result with a `pin_failed` or `cleanup_failed` warning.
The original keyed receipt keeps that warning. The human and agent views expose `pin_pending`
for the selected revision and drop its warning once pinning succeeds. The default wait for
either callback is ten seconds (`effect_timeout_ms`). A late pin must finish before cleanup runs
for that review, so kinds should bound their own I/O.

The store starts retries in the background when it opens and after failures. Each record retries
after one second, then twice as long each time up to a minute. Separate reviews can proceed
concurrently. If the kind is no longer registered or the callback returns `Error::Permanent`,
the store reports the reason and stops retrying. Affected revisions show `pin_abandoned`.
A missing local commit is permanent. Cleanup of a missing repository succeeds.

The gate considers any review whose kind supplies the requested identity in the named scope
*(proposed)*. A kind that supplies no identity stays out of that query.

| Store operation | Question | Plan |
| --- | --- | --- |
| Prepare | Check the question and optional context. Return no items. Refuse a revision. | Store the Markdown and validate section targets. |
| Default options | *Answer* with a note | *Proceed* or *Revise* |
| Carry a list | Nothing to carry | Keep a section id when it moves. Report changed text so the core drops its check-off. |
| Anchor | The question itself, summarised by its title | A paragraph id and text span, with a quote and a heading for the summary |
| Move an anchor | No revisions | Find the span in the new paragraph, or report it outdated. The original quote stays. |
| Response data | No extra data | No extra data |
| Pin | Nothing to retain | Retain attachments under the review id and revision number |
| Gate and cleanup | No identity or resources | No identity. Release any attachments after removal. |

## The kinds planned

**`code`** is the subject of the other documents.

**`question`** is the simplest kind and the second to be built, straight after blocking code reviews. In a long agent session, a question
asked in chat scrolls away and is lost. Posted as a review, it sits in the queue until you answer
it, and the agent can wait on it or carry on.

```json
{
  "repo": "/home/me/dev/app",
  "question": "The export endpoint can stream rows or build the file in memory. Which do you want?",
  "options": [
    { "id": "stream", "label": "Stream", "detail": "Constant memory. Errors after the first byte cannot change the status code." },
    { "id": "buffer", "label": "Buffer", "detail": "Simple error handling. Memory grows with the export." }
  ],
  "recommended": "stream",
  "mode": "blocking",
  "context": { "review": "rv_7f3a", "path": "src/export.rs", "lines": [12, 40] }
}
```

A question's choices are the same options every review has, and its answer is an ordinary
response: one option chosen, and a note. A question with no choices to offer sends no options and
gets one, *Answer*, with your note as the answer. So a question needs nothing from the core that a
code review does not already use.

An agent that asked a blocking question was waiting for the answer, and any answer ends the wait.
The go-ahead flag is not used by a question: it says that a reviewed tree may land
([review-model.md](review-model.md#responding)), and a question has no tree.

The optional `context` links a question to a place in a code review, so the question can be shown
beside the code it is about.

A question in the queue is only useful if you know it is there. The daemon sends a desktop
notification when a blocking review or question arrives, and the queue shows a count.

Building this kind early is a first test of the core: if adding it requires changes to the core, the
core has assumed too much about code. It is a weak test, because a question has no items, one
revision that never changes, and no anchors inside it at first. The `plan` kind, which has text anchors and revisions, is the real one.

**`decision`** records a choice the agent already made that the request did not dictate: what it
chose, what else it considered, and why. You accept it or override it. It is usually non-blocking.
Over time the accepted decisions for a repository become a record of how it should be worked on.

**`plan`** is a markdown document reviewed before work starts, with comments anchored to text and
revisions as the agent reworks it. It is shown by the built-in Markdown renderer, whose blocks map
back to source lines ([code-intelligence.md](code-intelligence.md#markdown)).

`decision` and `plan` ship with Review Master and have their own tools. Where possible they are
written as declarative kinds (below), which tests that mechanism on real use.

## Plugins

Two levels of plugin are planned. They differ in how much they can do and how much trust they need.

### Level 1: declarative kinds

A declarative kind is a manifest file. It contains no code. It declares the payload schema, the default
options and the schema of any data a response carries, and lays out the view from blocks the UI
already has:

- text and markdown
- single and multiple choice
- a checklist with pass, fail and a note per line
- a free-text answer
- an image or a gallery, with click-to-pin comments
- file attachments and links
- a command to copy (for example, how to launch a build)

That covers a lot. A **gameplay decision** is a prompt, a gallery of screenshots or a clip, and a
choice. A **playtest** is a launch command and a checklist. A **copy review** is a text block and
comments. None needs code.

A sketch of a manifest:

```toml
kind = "playtest"
title = "Playtest"
description = "Ask the owner to run a build and check a list of behaviours."

[payload]
schema = "payload.schema.json"

[response]
schema = "response.schema.json"

[[view]]
block = "markdown"
from = "payload.brief"

[[view]]
block = "command"
from = "payload.launch"

[[view]]
block = "checklist"
from = "payload.checks"
into = "response.data.results"

[agent]
guidance = "guidance.md"

[[setting]]
key = "default_timeout_minutes"
type = "integer"
default = 30
description = "How long a playtest request stays at the top of the queue."
```

A kind's guidance follows the same rule as the built-in guidance: goals and reasons for a capable
agent, not procedures ([D17](decisions.md#d17-agent-facing-guidance-assumes-capable-agents)).

Settings declared here join the settings registry, so they can be searched and changed like any
built-in setting. See [configuration.md](configuration.md#plugins).

A manifest can live in the user's config directory, or in a repository under
`.review-master/kinds/` so that a project carries its own kinds. Like the rubric, repository
manifests are read from the default branch, never from a change under review.

### Level 2: renderer plugins

Some subjects need a view the built-in blocks cannot give: a 3D model you can orbit, a video with
frame stepping, a level map. A renderer plugin adds a web bundle to a manifest.

- The bundle runs in a **sandboxed frame** inside the review UI, served from an origin of its own,
  separate from the UI's. The sandbox keeps it away from the rest of the page and from the daemon's
  API. A content security policy on the framed document, set by the daemon and not by the plugin,
  is what blocks network requests. Navigation of the frame has to be blocked as well, since a
  frame that can navigate itself can leak data through the address, and the sandbox rules allow a
  frame to navigate itself. How that is prevented is not designed yet. A plugin's "no outbound
  communication" is a promise only once a test shows it.
- It talks to the host through a small message API: get the payload, get an attachment, create an
  anchor, focus an anchor, report the target under the pointer, report the response.
- A frame that has focus receives the keys. The plugin passes on the keys it does not use, so the
  host's keys (`c`, `q`, the palette) work over a plugin's view as they do over code.
- **Anchors are the plugin's own.** A 3D viewer's anchor might be a point on the mesh and a camera
  pose. The core stores it without interpreting it. Because an agent cannot read a camera pose, the
  plugin must also give each anchor a **text summary**, and may give a **snapshot image**. The agent
  receives the summary, the snapshot and the comment.

The core still supplies the queue and history, modes, threads, responses and delivery. A renderer plugin writes
only the view.

This is one of the reasons the UI is a web client. A sandboxed frame is a well-understood way to run
third-party view code safely, and the web has a ready ecosystem for exactly these views. A native UI
would need its own plugin runtime.

### Not planned: plugins that run in the daemon

A plugin that runs code inside the daemon could add derived data, such as thumbnails for a model
format. It would also run with access to your repositories. The proposal is to avoid this. Agents
already run code, so a kind that needs derived data asks the agent to compute it and attach it.

## Attachments

Kinds other than code need files. The daemon keeps a content-addressed attachment store: the
agent's MCP shim reads the file and uploads it, and the daemon names it by its hash. Identical files
are stored once, and a payload refers to attachments by hash. The daemon never opens a path that a
request names, so the store cannot be used to read arbitrary files once the daemon is reachable from
another machine. Attachments are served to the UI from the same separate origin as plugin bundles.
For `code`, the git object database plays this role and no attachment is needed.

## What agents call

Built-in kinds get their own MCP tool, and a command to match, because named, typed fields are
easier for an agent to call correctly:

| Tool | Kind |
| --- | --- |
| `submit_review` | `code` |
| `ask_question` | `question` |
| `record_decision` | `decision` |
| `submit_plan` | `plan` |

Plugin kinds share two generic tools, so that installing a plugin does not add to every agent's tool
list:

| Tool | Purpose |
| --- | --- |
| `list_kinds` | The kinds available for a repository, each with a one-line description |
| `submit` | Takes a kind, a payload and a mode. The payload is validated against the kind's schema. |

`get_guidelines` takes a kind and returns its payload schema and its guidance. `wait_for_feedback`,
`get_review`, `reply_to_thread`, `withdraw_review` and `list_reviews` work for every kind. So do the
viewer tools, `get_context`, `show` and `annotate`: a place is an anchor of whatever kind is on
screen, so an agent can point at a paragraph of a plan as it can at lines of code.

## What the code milestones must respect

So that this stays possible, the first implementation keeps to these rules even though it ships one
kind:

1. The core's tables and types are the ones in the core schema above. Kind-specific data lives in
   documents that the kind validates.
2. The core calls the kind through the interface listed above. `code` is its first
   implementation, not a special case. Pinning commits, diffing and coverage live in the kind.
3. In the client, the queue and history, the header, the thread list and the response controls belong to the
   shell. The code viewer is mounted as the renderer for one kind.
4. Events carry the kind and an anchor made of a summary and opaque data. Nothing in delivery
   assumes lines and paths.
5. Before the core schema is fixed in the first milestone, the kind interface is written out on
   paper for `question` and for `plan`, to find what the core would have to assume. `plan` matters
   most, because it has anchors and revisions that are not code.
6. The `question` kind is built straight after blocking code reviews work, as the first check in
   running code that rules 1 to 4 held.
