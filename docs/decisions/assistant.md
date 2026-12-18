# Decisions: agents in the viewer and the assistant

Who answers a question, how the assistant connects, where answers appear, voice, and changing
code. Most of this is not built; what an unbuilt part must satisfy is on
[planned.md](../planned.md). The [index](README.md) lists every decision.

## D10: Assistant runtime

**Decision.** Offer both ways to connect and let the person pick: a coding agent's own client, run
as a subprocess and given the tools over MCP, or a small loop in the daemon against provider APIs,
with an API key or a local model. Nothing is used until a connection is chosen
([D12](principles.md#d12-settings)).

**Status.** From the owner 2026-12-11. Not built. The checks for each client are open (see
[planned.md](../planned.md#the-built-in-assistant)).

**Reason.** The tools are defined once and served by the daemon, so both ways share the read
tools, the handles, the location check and the viewer tools, and differ only in what runs the
conversation. Serving the tools over MCP is the same mechanism outside agents use (D20).

**What would change it.** If no client passes the checks, the wrapped client is dropped. If the
wrapped client proves fast enough and is what people pick, the daemon's loop may not be worth
keeping for more than one provider.

**Alternatives.** Each way alone. The daemon's loop needs an API key that many people lack, and a
loop maintained per provider. A wrapped client is slower, uses more tokens, needs its own tools
reliably off, and depends on each agent's terms.

## D11: Voice providers

**Decision.** A provider interface in the daemon. The default on each platform is the best option
that keeps audio on the machine: the operating system's recogniser where it is good, a local model
elsewhere. A cloud provider is used only when selected, and all of it is configurable.

**Status.** Proposed. Not built.

**Reason.** Privacy, and no download by default. Review speech is full of identifiers.

**What would change it.** Measurements on each platform of latency, accuracy on review speech and
model size. Which browsers offer on-device recognition. Whether the operating system's recogniser
can be reached from the daemon, or only from the desktop shell.

**Alternatives.** The operating system's recognition: not on every platform, and it needs a native
process with microphone permission. A local model: a download, and speed depends on the machine. A
cloud API: needs a key, and audio leaves the machine. The browser's recognition: missing in some
browsers, and some send audio to a server.

## D14: Changing code from inside Review Master

**Decision.** None yet. It is a possibility, not a requirement, and review and exploration come
first. If it is taken, it is a separate role, the worker, distinct from the read-only assistant,
and every result comes back as a diff in the viewer.

**Status.** Under consideration.

**Reason.** For: you read and agents write, so asking for the next change where you read keeps the
loop in the viewer. Against: nothing else here can change your code, and this brings permissions,
collisions with agents working in the tree, and a pull towards being an agent front end.

**What would change it.** Using the review and exploration loop for real, and seeing how often the
next step is a small change request and how awkward it is to make elsewhere.

**Alternatives.** None recorded beyond not doing it.

## D16: Who answers a question

**Decision.** A built-in assistant is required, because quick one-off questions about a code base
are worth answering without leaving the window. The viewer's tools are open to every agent (D20),
so the assistant is one caller among them. A question for the submitting agent is a comment
([D25](reviews.md#d25-one-list-of-everything-and-plain-comment-and-question-boxes)).

**Status.** From the owner 2026-12-11. Where `q` goes is set by D25 and D27.

**Reason.** Questions about intent need the author. Questions about the code as it is can be
answered by any reader, much of it without a model. An author is not a neutral witness of its own
work, so for "is this right?" a second reader answers better.

**What would change it.** None recorded.

**Alternatives.** A built-in model only: it guesses at intent. Agents only: an answer takes an
agent's turn, comes only if the agent is still listening, and spends the author's context.

## D20: The viewer's tools are open to any agent

**Decision.** The tools that drive the viewer are the design. Any agent can call them, including
one started elsewhere. The built-in assistant is another caller, with one more tool,
`draft_comment`. An agent can leave annotations on code.

**Status.** From the owner 2026-12-11. Built except `draft_comment`.

**Reason.** The agent you already work with has the context and is already paid for, so help with
reading code needs no model or key inside Review Master. The infrastructure is built once.

**What would change it.** None recorded.

**Alternatives.** The tools as the built-in assistant's private equipment: outside agents could
not help without a model inside Review Master. An offer to accept before the view moves: a move is
undone with one key.

## D27: Questions are answered where they are asked

**Decision.** `q` is to open a question box at the target, with the answer in that box. Several can
be open, each keeping its answer. A second key asks about the target in the chat, with the place
attached, and `a` opens the chat. A box and a chat message are one thing: a conversation that may
have a place attached.

**Status.** From the owner 2026-12-11. Not built. The second key, `Shift-q`, is proposed.

**Reason.** Reading an answer in a panel means looking back and forth, and needs the panel open.
Several questions in one chat run together.

**What would change it.** None recorded.

**Alternatives.** Answering every question in the chat, for the reasons above. A box that can be
sent to the submitting agent: a box never changes kind (D25).

## D28: Model, effort and selectors are set in the assistant panel

**Decision.** The panel, beside the message box, picks the model, the effort and the person's own
selectors, each a drop-down with any number of options. A question box is never configured when it
opens. It uses the panel's choices by default, or defaults of its own, chosen by a setting.

**Status.** From the owner 2026-12-11; the setting names are proposed. The settings are declared;
the panel is not built.

**Reason.** Pressing `q` and then choosing a model would be a nuisance. Some people want quick
questions on a faster model or in a shorter style.

**What would change it.** None recorded.

**Alternatives.** A pair of buttons for a selector: a list allows any number of options.
