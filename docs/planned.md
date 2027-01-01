# Planned work

Nothing on this page is built yet; it records decided designs and constraints for upcoming work. Order and open questions live in [roadmap.md](roadmap.md).

## The built-in assistant

Required ([D16](decisions/assistant.md#d16-who-answers-a-question)) and connects in either way decided in [D10](decisions/assistant.md#d10-assistant-runtime). Only its settings exist today.

- In-window chat for quick questions without leaving the viewer, using the same viewer tools as external agents plus `draft_comment` (marked as assistant-authored for you to post or discard).
- Navigation finds locations while the model chooses what matters and explains why, so answers stay fast, cheap, and current — even on unprepared repositories while indexing runs. Each message carries the active view (review, file, visible range, selection, pointer target).
- Tool actions (open, highlight, location list, reading list) update the view as calls arrive, before text completes; every code reference is a checked location link.
- **Read tools:** list files, list changes, read lines, outline, diff, search, definition, references, related files, and threads. Read-only; on for the assistant, off by default for external agents (which pay in context for every tool and usually have their own checkout; a setting turns them on). When built, they join [agents.md](agents.md).

### Boundaries

Because reviewed code and agent notes are untrusted and may carry prompt injections:

- Read-only towards code, repositories, and disk — can only edit Review Master settings when asked (using the same two settings tools, with an undo notice).
- Never checks off items, resolves threads, or responds to reviews.
- Moves the view only when asked, recording every jump in jump history.
- No network tools; nothing leaves except model calls.
- Outputs restricted Markdown: no HTML, no images, links only to code locations.

A hostile file can therefore cause at most a misleading answer (checked by location links), a misleading draft (the mark stays on the posted comment, and the agent is told a model wrote it), or an undoable setting change. Settings that run repository code or send code/audio externally are the open point in [D12](decisions/principles.md#d12-settings).

### Questions and selectors

- An empty question asks to explain the target.
- Questions are private: not threads, not stored in the review, emit no events, never go to the submitting agent, and do not affect the queue. One action converts an answer to a marked comment draft.
- Each question keeps its own box; closing it leaves a line and overview marker. If you moved away before the answer arrives, a notice offers to jump back.
- A **selector** is a user-defined choice whose options attach prompt text to every question; Review Master gives it no meaning (none by default; any number allowed; their prompts are sent together and may be empty; e.g., `assistant.selectors.explanation` with *Simple* / *Detailed*). Choices persist from the next question and are palette commands.

### Connecting it

- Off until you configure a connection ([D12](decisions/principles.md#d12-settings)). The panel lists locally available options; keys are read only after their option is chosen, and nowhere else is searched.
- Code leaves the machine only when you use the assistant, only to the named active connection; can be disabled globally or per repository without affecting the rest of the app.
- Wrapped coding-agent clients receive only the request, active view, and tool purpose ([D17](decisions/principles.md#d17-agent-facing-guidance-assumes-capable-agents)).
- A wrapped client is offered only if, for that client and version: edit/shell/web/browser/computer tools are disabled; user MCP servers, hooks, skills, and instruction files do not load; it starts in an empty directory; provider keys are stripped (since it might bill a key instead of the chosen subscription); session files stay in Review Master's directory; and a per-session credential exposes only the assistant's tools.
- Before shipping an option, verify its actual tools, loaded files, sign-in behavior, written files, terms of service, latency, and token overhead. An option existing does not prove isolation.

### Done when

- Known-answer test questions on a real review measure per-model location accuracy and time to first visible action (tool call to list on screen is a [budget](budgets.md)).
- Asking where something is handled (typed or spoken) and stepping through checked locations beats manual search; on an unfamiliar repository, a reading list and a few questions orient you faster than reading in an editor.

## Voice

Dictation is planned; reading answers aloud is open. Provider choices are in [D11](decisions/assistant.md#d11-voice-providers), to be settled by measurement.

- **Where:** comment/question boxes, chat, review and response notes. With the pointer on code and no field open, holding the key opens a question box there and releasing sends it.
- **Trigger:** hold-to-talk or tap-to-toggle; text streams in with silence trimmed. Releasing only sends assistant questions (never comments), and only after final transcription.
- **Vocabulary:** on-screen identifiers (file symbols, selection, current item) serve as hints (e.g., "session store load" → `SessionStore::load`).
- **Clean-up:** local rules by default; model-based cleanup is off until enabled because it sends text to the assistant's provider.
- **Capture & privacy:** requires a secure origin (loopback counts; remote needs HTTPS). Records only while active with a visible indicator; audio is not stored. Hosted speech providers receive on-screen hints; dictated questions go to the assistant's provider like typed ones.
- **Budget:** first partial text within 500 ms locally ([budgets.md](budgets.md#not-yet-measured)).

## Precise navigation

Parser navigation and [SCIP indexes](indexes.md) are built ([D3](decisions/reading.md#d3-navigation-without-a-language-server), [D38](decisions/reading.md#d38-indexers-are-fetched-builds-run-in-the-daemon)); security rules for found indexes and repository code are in [security.md](security.md#repository-content-is-untrusted). Remaining work:

- `tags` files contribute name-only matches (shown as lists).
- Extend index builds ([#491](https://github.com/JosephWest2/review_master/issues/491)) to C and C++, plus a live language-server tier.
- Mark precise answers as precise; promote tiers only via the window offer.
- **Go to implementation** for implementing types, methods, and subclasses (structural interfaces in Go/TypeScript require separate evidence).

Language tier goals:
- **First class** (import resolution + [accuracy bar](budgets.md#navigation-accuracy-bar-proposed); no language meets the bar yet, and one that misses it is not called first class and shows best matches more often, tracked in [#55](https://github.com/JosephWest2/review_master/issues/55)): Rust, TypeScript/JavaScript (with JSX), Python, Go, C, C++, Java, C#, PHP.
- **Navigate** (definitions, references, outlines, go to implementation — last two not built for any language): Kotlin, Swift, Ruby, Zig, Lua.
- **Highlight:** JSON, TOML, YAML, HTML, CSS, SQL, shell, config/markup (see [parser-support.md](parser-support.md#what-colours-a-language) for syntax definitions without grammars). Markdown is also rendered.

## Reading and commenting

- **Touched symbols:** in a comparison, the file's symbol list marks changed symbols and offers a toggle to show only them.
- **Rendered Markdown:** block-level pointing, comments (anchored to source lines), and questions; margin bars for changed blocks; repository images and a small set of safe README HTML tags.
