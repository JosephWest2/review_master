# Decisions

Each decision states what was decided, its status, the reason, what would change it, and the
alternatives considered, each with a short reason where there is one. A requirement that a change
must keep belongs on [requirements.md](../requirements.md), not in a decision.

**Statuses.** *Accepted* means the owner agreed, on the date given. *Accepted as built* means it
is built this way and the owner has accepted that as the working choice. *From the owner* is a
working design the owner gave, and parts of it may be unbuilt or proposed. *Proposed* and *Under
consideration* are not yet agreed. Only the owner moves a decision to *Accepted*.

| # | Decision | Status | Page |
| --- | --- | --- | --- |
| D1 | [Application shell](platform.md#d1-application-shell) | Accepted 2026-12-12; shell details proposed | platform |
| D2 | [Code viewer](platform.md#d2-code-viewer) | Accepted 2026-12-12 | platform |
| D3 | [Navigation without a language server](reading.md#d3-navigation-without-a-language-server) | Accepted 2026-12-19; parser tier and index built (index builds for Rust, TypeScript, JavaScript, Python, Go, Java and C#), language-server tier not | reading |
| D4 | [Enforcing a blocking review](reviews.md#d4-enforcing-a-blocking-review) | Accepted as built | reviews |
| D5 | [One Rust daemon](platform.md#d5-one-rust-daemon) | Accepted as built | platform |
| D6 | [Feedback delivery](platform.md#d6-feedback-delivery) | Accepted as built; callback URL not built | platform |
| D7 | [Where highlighting happens](platform.md#d7-where-highlighting-happens) | Accepted as built | platform |
| D8 | Plugin mechanism | Set aside by D34 | — |
| D9 | [Reading repositories](platform.md#d9-reading-repositories) | Accepted as built, 2026-12-17 | platform |
| D10 | [Assistant runtime](assistant.md#d10-assistant-runtime) | From the owner 2026-12-11; per-client checks open; not built | assistant |
| D11 | [Voice providers](assistant.md#d11-voice-providers) | Proposed; not built | assistant |
| D12 | [Settings](principles.md#d12-settings) | Accepted 2026-12-11; one point open | principles |
| D13 | [A diff is a layer](principles.md#d13-a-diff-is-a-layer) | Accepted 2026-12-11; the control's form is D29 | principles |
| D14 | [Changing code from inside Review Master](assistant.md#d14-changing-code-from-inside-review-master) | Under consideration | assistant |
| D15 | [Pointing, not a cursor](reading.md#d15-pointing-not-a-cursor) | Accepted 2026-12-19; built | reading |
| D16 | [Who answers a question](assistant.md#d16-who-answers-a-question) | Settled 2026-12-11; routing of `q` superseded by D25 and D27 | assistant |
| D17 | [Agent-facing guidance assumes capable agents](principles.md#d17-agent-facing-guidance-assumes-capable-agents) | Accepted 2026-12-11 | principles |
| D18 | [The submission sets the response options](reviews.md#d18-the-submission-sets-the-response-options) | Accepted as built | reviews |
| D19 | [Mechanism in the core, behaviour in configuration](principles.md#d19-mechanism-in-the-core-behaviour-in-configuration) | Accepted 2026-12-19; selectors not built | principles |
| D20 | [The viewer's tools are open to any agent](assistant.md#d20-the-viewers-tools-are-open-to-any-agent) | Accepted 2026-12-19; built except `draft_comment` | assistant |
| D21 | [A queue and a history, and status that does not follow Git](reviews.md#d21-a-queue-and-a-history-and-status-that-does-not-follow-git) | Accepted as built | reviews |
| D22 | [Exploring and reviewing are one system](reviews.md#d22-exploring-and-reviewing-are-one-system) | Accepted as built | reviews |
| D23 | Changes from the outside review of 2026-12-11 | Proposed; no body: its changes live in [D4](reviews.md#d4-enforcing-a-blocking-review), [security.md](../security.md) and [agents.md](../agents.md) | — |
| D24 | [Solid code, a plain header and a curated reading list](reading.md#d24-solid-code-a-plain-header-and-a-curated-reading-list) | Accepted as built | reading |
| D25 | [One list of everything, and plain comment and question boxes](reviews.md#d25-one-list-of-everything-and-plain-comment-and-question-boxes) | Plain comments accepted 2026-12-12; launcher built; question box not built | reviews |
| D26 | [A right panel that can be put away](reading.md#d26-a-right-panel-that-can-be-put-away) | From the owner 2026-12-11; a working reference, not final; note bar and summary built, right panel not | reading |
| D27 | [Questions are answered where they are asked](assistant.md#d27-questions-are-answered-where-they-are-asked) | From the owner 2026-12-11; not built | assistant |
| D28 | [Model, effort and selectors are set in the assistant panel](assistant.md#d28-model-effort-and-selectors-are-set-in-the-assistant-panel) | From the owner 2026-12-11; settings declared, panel not built | assistant |
| D29 | [A compact comparison control that agents can set](reading.md#d29-a-compact-comparison-control-that-agents-can-set) | Accepted as built | reading |
| D30 | [File filters in the explorer](reading.md#d30-file-filters-in-the-explorer) | Accepted as built | reading |
| D31 | [A pull request can be reviewed](reviews.md#d31-a-pull-request-can-be-reviewed) | From the owner 2026-12-11; not built; proposed for after the first usable version | reviews |
| D32 | [The sections of a reading list are free-form](reviews.md#d32-the-sections-of-a-reading-list-are-free-form) | Accepted 2026-12-12; built | reviews |
| D33 | [An item the owner added is the owner's](reviews.md#d33-an-item-the-owner-added-is-the-owners) | Accepted as built | reviews |
| D34 | [Project scope](principles.md#d34-project-scope) | Accepted 2026-12-12 | principles |
| D35 | [Documentation beside the code](reading.md#d35-documentation-beside-the-code) | Accepted 2026-12-12; built | reading |
| D36 | [Go is parsed with a maintained fork of its grammar](reading.md#d36-go-is-parsed-with-a-maintained-fork-of-its-grammar) | Accepted 2026-12-20; built | reading |
| D37 | [Navigation reads `Cargo.toml`](reading.md#d37-navigation-reads-cargotoml) | Accepted 2026-12-20; built | reading |
| D38 | [Indexers are fetched, builds run in the daemon](reading.md#d38-indexers-are-fetched-builds-run-in-the-daemon) | Proposed; built for Rust, TypeScript, JavaScript, Python, Go, Java and C#; builds after one yes accepted 2026-12-28 | reading |
| D39 | [Agents can read the reader's ticks](reviews.md#d39-agents-can-read-the-readers-ticks) | Accepted 2026-12-22; built | reviews |
| D40 | [Any changed file can be marked as read](reviews.md#d40-any-changed-file-can-be-marked-as-read) | From the owner 2026-12-28; built | reviews |
| D41 | [A second pane instead of Peek](reading.md#d41-a-second-pane-instead-of-peek) | From the owner 2026-12-28; built | reading |
| D42 | [Markdown opens as a page](reading.md#d42-markdown-opens-as-a-page) | From the owner 2026-12-31 | reading |
| D43 | [Each explanation has a reading list of its own](reviews.md#d43-each-explanation-has-a-reading-list-of-its-own) | From the owner 2026-12-30; built | reviews |
| D44 | [A name is found in the parser's index](reading.md#d44-a-name-is-found-in-the-parsers-index) | One box from the owner 2026-12-30, the rest proposed; built | reading |
| D45 | [The lists and the code lie on a background](platform.md#d45-the-lists-and-the-code-lie-on-a-background) | The look from the owner 2026-12-31, the rest proposed; built | platform |
| D49 | [File icons come in sets and take the scheme's colours](platform.md#d49-file-icons-come-in-sets-and-take-the-schemes-colours) | The sets and colours from the owner 2027-01-02, the default proposed; built | platform |
