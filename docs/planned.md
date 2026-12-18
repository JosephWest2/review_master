# Planned work

Nothing here is built: this is what is decided and what the work must satisfy. A built part
leaves for the code and [using.md](using.md), a lasting requirement for
[requirements.md](requirements.md). Order and open questions: [roadmap](roadmap.md).

## The built-in assistant

It is required ([D16](decisions/assistant.md#d16-who-answers-a-question)) and connects in either
way [D10](decisions/assistant.md#d10-assistant-runtime) decides. Only its settings exist today.

- A chat inside Review Master for quick questions without leaving the window. It uses the viewer
  tools every agent has, plus one of its own: drafting a comment.
- The index finds and the model judges: navigation answers "where is this used", and the model
  picks what matters and says why. So answers are fast, cheap and as current as the viewer.
- It works on a repository nobody prepared, and can read while the index fills. Each message
  carries the view: review, open file, visible range, selection and target.
- Answers act on the view (open, highlight, location list, tour) as each call arrives, before the
  text ends. Every reference to code is a checked location link.
- **Read tools:** list files, list changes, read lines, outline, diff, search, definition,
  references, related files and threads. They change nothing. They are on for the assistant and
  off by default for outside agents, which pay in context for every tool and usually have their
  own checkout; a setting turns them on. Once built they join the table in [agents.md](agents.md).
- Read tools return handles that `show` and `annotate` accept. A handle names one state of the
  snapshot and is carried forward by its text when a working tree changes. A location with
  neither a handle nor a quote is unverified (the quote check is built; see [agents.md](agents.md)).
- **Drafting a comment** leaves a draft marked as the assistant's, for you to post or discard.

### What it may do

- It is read-only towards code, the repository and the disk, except Review Master settings when
  you ask, through the two settings tools outside agents use. Each change shows an undo.
- It never checks an item off, resolves a thread or responds to a review.
- It moves your view only when asked, and every jump goes into the jump history.
- It has no network tools: nothing leaves except the model calls.
- Answers are restricted Markdown: no HTML, no images, links only to locations.

The reason: code under review and agents' notes are untrusted and may carry instructions. With
these limits a hostile file can cause only a misleading answer (every claim has locations), a
misleading draft (the mark stays on the posted comment, and the agent is told a model wrote it) or
a changed setting (a notice with an undo). Settings that run repository code or send code or audio
somewhere new are the open point in [D12](decisions/principles.md#d12-settings).

### Questions and the chat panel

[D27](decisions/assistant.md#d27-questions-are-answered-where-they-are-asked) makes question
boxes and the chat one conversation;
[D28](decisions/assistant.md#d28-model-effort-and-selectors-are-set-in-the-assistant-panel) puts
model, effort and selectors in the panel. Beyond those:

- An empty question asks for an explanation of the target.
- A question is private: not a thread, not stored in the review, no events, not sent to the
  submitting agent, and the queue is unchanged. One action makes it a comment draft, marked.
- Each question keeps its own box. A closed box leaves a marker by the line and in the strip. If
  you have moved on when the answer arrives, a notice offers to take you back.

A **selector** is a drop-down list you define, each option carrying prompt text sent with every
question; Review Master gives it no meaning. None exist by default, any number can, their prompts
are sent together and a prompt may be empty (example: `assistant.selectors.explanation`, *Simple*
and *Detailed*). A choice sticks from the next question; each option is a palette command.

### Connecting it

- It is off until you set up a connection ([D12](decisions/principles.md#d12-settings)). The panel
  lists the ways available on this machine and you pick one. A key is read only once its way is
  picked, and nowhere else is searched for keys.
- Code leaves the machine only when you use the assistant, only to the connection in use, which
  the panel names. It can be turned off globally or per repository; without it everything else
  works. Keys stay in the daemon ([security.md](security.md#agents-the-viewer-tools-and-settings)).
- A coding agent's client that Review Master wraps is told only the request, where you are and
  what the tools are for ([D17](decisions/principles.md#d17-agent-facing-guidance-assumes-capable-agents)).

A wrapped client is offered only if, for that client and version: its edit, shell, web, browser
and computer tools are off; none of the user's MCP servers, hooks, skills or instruction files
load; it starts in an empty directory; provider keys are removed, since it might bill one instead
of the chosen subscription; it keeps no session file except where Review Master puts it; and a
one-session credential opens only the assistant's tools.

Before an option ships, the client is tested (its real tools, what it loaded, how it signed in,
what it wrote), its terms are reread, and its added latency and tokens are measured. An option
existing does not show isolation. It is slower and shares the subscription's limits, but many
would sooner use a subscription than set up a key.

### Done when

- Test questions with known answers on a real review measure, per model, correct locations and
  time to the first visible action. Tool call to list on screen is a [budget](budgets.md).
- The owner can ask where something is handled, typed or spoken, and click through checked
  locations faster than searching by hand; on an unseen repository, a tour and a few questions
  give a working picture faster than reading it in an editor.

## Voice

Dictation is planned; reading answers aloud is an open question. Provider options are
[D11](decisions/assistant.md#d11-voice-providers), settled by measurement.

- **Where:** comment and question boxes, the chat, review and response notes. With the pointer on
  code and no field open, holding the key opens a question box there and releasing sends it.
- **The key:** held to talk or tapped to toggle; text streams in, silence is trimmed. Releasing
  sends only a question to the assistant, never a comment, and only after the final transcription.
- **Vocabulary:** names on screen (file symbols, selection, current item) are hints, so "session
  store load" can become `SessionStore::load`.
- **Clean-up:** local rules by default. A model-based pass is off until turned on, because it sends
  the text to the assistant's provider.
- **Default provider:** the best one that keeps audio local, the operating system's or a local
  model downloaded once with progress. A cloud provider only when you or your agent select it.
- **Where it runs:** in the daemon, which holds keys and models; the window streams the microphone
  to it. Capture needs a secure origin: loopback counts; another machine needs HTTPS.
- **Privacy:** it records only while the key is held or toggled on, and shows it. Audio is not
  stored. With hosted providers, the names on screen go to the speech provider and a dictated
  question to the assistant's provider, as a typed one does.
- **Budget:** first partial text in 500 ms locally ([budgets.md](budgets.md#not-yet-measured)).

## Precise navigation

The parser tier is built; this refines it
([D3](decisions/reading.md#d3-navigation-without-a-language-server)). Security rules for found
indexes and repository code are in [security.md](security.md#repository-content-is-untrusted).

- **A supplied SCIP index** is [#260](https://github.com/JosephWest2/review_master/issues/260).
  An index is believed only after a check against the commit it claims; one from another or dirty
  tree is refused, and a file whose places do not hold the index's names uses the parser. The
  other side of a comparison uses the parser unless a second index is attached.
- **An index in the repository** (SCIP or LSIF) is used unasked, checked at both ends of each
  answer, and labelled as from the repository. It names no commit, so it drives a jump only where
  the parser reaches no different answer through an import; otherwise both are listed.
- A `tags` file adds name matches only, so its answers are lists.
- **Building an index** with a tool on the machine is a one-click offer beside a best match, then
  kept current in the background. Not automatic, because it can take minutes and gigabytes and run
  project code; a setting makes it so. Survey toolchains and measure indexers before building it.
- **A live language server**, if still wanted, is off until turned on for a repository, as it may
  run the change's build scripts. It gives nothing for the base side.
- Precise answers are marked precise; the window promotes these tiers only through the offer.
- **Go to implementation** finds implementing types, methods and subclasses. Structural
  interfaces (Go, TypeScript) need separate evidence.

Language goals, by level:

- **First class**, with import resolution and the
  [accuracy bar](budgets.md#navigation-accuracy-bar-proposed): Rust, TypeScript and JavaScript
  (with JSX), Python, Go, C and C++, Java, C#, PHP. No language meets the bar yet; one that misses
  it is not called first class and shows best matches more often. The study is
  [#55](https://github.com/JosephWest2/review_master/issues/55).
- **Navigate**, with definitions, references, outlines and go to implementation (the last two not
  built for any language): Kotlin, Swift, Ruby, Zig, Lua.
- **Highlight**, a grammar and highlight query: JSON, TOML, YAML, HTML, CSS, SQL (no grammar yet),
  shell, other config and markup. Markdown is also rendered.

## Reading and commenting

- **The symbols list** ([D15](decisions/reading.md#d15-pointing-not-a-cursor)): the open file's
  functions, types and methods, nested, in file order. Hidden until asked for, then kept in the
  right panel. Selecting scrolls, typing narrows, the symbol around the target is marked. With a
  comparison, touched symbols are marked and a toggle shows only those.
- **Rendered Markdown** takes pointing, comments and questions on a block; a comment is anchored
  to its file lines, and changed blocks get a margin bar. Relative links open the file at the same
  snapshot, repository images are shown, and a few harmless README tags are kept.

## Reviewing a pull request

The owner wants a pull request to open as a review, its description as the summary
([D31](decisions/reviews.md#d31-a-pull-request-can-be-reviewed)). The plan is issue
[#20](https://github.com/JosephWest2/review_master/issues/20).

## Changing code from inside

Under consideration, not a requirement; review and exploration come first. Recorded so the design
does not rule it out ([D14](decisions/assistant.md#d14-changing-code-from-inside-review-master)).
