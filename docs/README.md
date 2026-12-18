# The documents

These pages say what Review Master does, how it is built and why. Each page has one topic and
one kind:

- **Product:** what a person sees and can do. For the owner and anyone using the app.
- **Design:** how a part works and why, with its requirements. For agents changing it, and
  the owner.
- **Reference:** the exact interface that agents and the client call. For agents.
- **Language support:** what the reader gets in one language. For the owner, and agents adding
  a construct.
- **Measurement:** dated results against the budgets. For the owner, and agents checking a budget.
- **Decision:** one decision record. For the owner.
- **Plan:** what is next, and earlier plans. For the owner.

The writing rules are in `AGENTS.md` under "Writing the documents".

The pages are being split into the layout below. The plan, and the map from each old section
to its new page, is in [restructure/README.md](restructure/README.md). Until a group of pages
lands, its text is still in the old file named in the last column. After the move, each old
file keeps its headings, and each heading links to where its text went.

## Start here

| Page | Kind | What it is for | Now in |
| --- | --- | --- | --- |
| `overview.md` | Product | What Review Master is, its priorities, the ideas it rests on, scope | [overview.md](overview.md) |
| `architecture.md` | Design | Processes, stack, what happens when an agent submits | [overview.md](overview.md) |
| `security.md` | Design | Trust boundaries, loopback checks, keys, untrusted repository text | [overview.md](overview.md) |
| `performance-budgets.md` | Design | The budgets every change is held to | [overview.md](overview.md) |
| `roadmap.md` | Plan | What works today, what is next, open questions | [roadmap.md](roadmap.md) |
| `history/requirements.md` | Plan | The original requests and where each is answered, if kept (question Q1) | [overview.md](overview.md) |
| `history/spikes.md` | Plan | The original study plans, only if the owner keeps them (question Q2) | [roadmap.md](roadmap.md) |

## Reviews

| Page | Kind | What it is for | Now in |
| --- | --- | --- | --- |
| `reviews/README.md` | Product | What a review is, what is compared | [review-model.md](review-model.md) |
| `reviews/reading-lists.md` | Design | Items, sections, who chooses the list | [review-model.md](review-model.md) |
| `reviews/responding.md` | Design | Modes, check-offs, answers, feedback as you go | [review-model.md](review-model.md) |
| `reviews/status.md` | Design | Queue and history, status, the undo window | [review-model.md](review-model.md) |
| `reviews/threads.md` | Design | Threads and comments | [review-model.md](review-model.md) |
| `reviews/revisions.md` | Design | Revisions | [review-model.md](review-model.md) |
| `reviews/events.md` | Reference | Events and what is stored | [review-model.md](review-model.md) |
| `reviews/store-boundary.md` | Design | The review store and code snapshots | [extensibility.md](extensibility.md) |

## Reading code

| Page | Kind | What it is for | Now in |
| --- | --- | --- | --- |
| `reading/README.md` | Product | Layout, one viewer with or without a diff, the reading list | [ui.md](ui.md) |
| `reading/code-viewer.md` | Product | The code viewer, pointing, the location list | [ui.md](ui.md) |
| `reading/markdown.md` | Product | Rendered Markdown and diagrams | [ui.md](ui.md) |
| `reading/finding.md` | Product | Search, the explorer and its filters | [ui.md](ui.md) |
| `reading/commenting.md` | Product | Commenting | [ui.md](ui.md) |
| `reading/keyboard.md` | Product | Keys, and working without a pointer | [ui.md](ui.md) |
| `reading/appearance.md` | Product | Appearance and review policy settings | [ui.md](ui.md) |
| `reading/performance.md` | Design | How the viewer stays fast | [ui.md](ui.md) |
| `code/snapshots.md` | Design | Snapshots, comparisons, content ids, caching | [code-intelligence.md](code-intelligence.md) |
| `code/git-reader.md` | Design | Reading Git without a checkout, and its limits | [code-intelligence.md](code-intelligence.md) |
| `code/diff.md` | Design | Diffs, rows, positions, degraded cases | [code-intelligence.md](code-intelligence.md) |
| `code/highlighting.md` | Design | Syntax highlighting | [code-intelligence.md](code-intelligence.md) |
| `code/markdown-rendering.md` | Design | Markdown parsing, the diagram sandbox, embedded HTML | [code-intelligence.md](code-intelligence.md) |

## Navigation

| Page | Kind | What it is for | Now in |
| --- | --- | --- | --- |
| `navigation/README.md` | Product | Jump or list, badges, outside answers, hover cards, find references | [code-intelligence.md](code-intelligence.md), [ui.md](ui.md) |
| `navigation/how-it-works.md` | Design | What is computed when, how a name is resolved, index limits | [code-intelligence.md](code-intelligence.md) |
| `navigation/documentation-excerpts.md` | Design | Which comment a hover card shows | [code-intelligence.md](code-intelligence.md) |
| `navigation/precise-index.md` | Design | Attached indexes and language servers | [code-intelligence.md](code-intelligence.md) |
| `navigation/accuracy.md` | Design | How navigation is measured, and the bar for a first-class language | [code-intelligence.md](code-intelligence.md) |
| `navigation/offline-reference.md` | Design | Reference cards for built-in and library names | [offline-reference.md](offline-reference.md) |
| `parser-support.md` and `parser-support/` | Language support | One page per language, with implementation notes (pull request #275) | |

## Agents

| Page | Kind | What it is for | Now in |
| --- | --- | --- | --- |
| `agents/README.md` | Reference | Design rules, transport, locations, which operations are where | [mcp-api.md](mcp-api.md) |
| `agents/submitting.md` | Reference | Submitting, amending and revising a review | [mcp-api.md](mcp-api.md) |
| `agents/reviews.md` | Reference | Reading reviews, recording a decision, repository reading lists | [mcp-api.md](mcp-api.md) |
| `agents/feedback.md` | Reference | Waiting for feedback, and what the agent is told | [mcp-api.md](mcp-api.md) |
| `agents/threads.md` | Reference | Starting and replying to threads | [mcp-api.md](mcp-api.md) |
| `agents/viewer-tools.md` | Reference | Showing and annotating in the open viewer | [mcp-api.md](mcp-api.md) |
| `agents/cli.md` | Reference | The command line | [mcp-api.md](mcp-api.md) |
| `agents/http-contract.md` | Reference | The local HTTP contract | [mcp-api.md](mcp-api.md) |
| `agents/client-api.md` | Reference | The API the viewer uses | [mcp-api.md](mcp-api.md) |
| `agents/viewer-data.md` | Reference | Viewer data: trees, rows, search, navigation | [viewer-api.md](viewer-api.md) |

## The assistant, settings and setup

| Page | Kind | What it is for | Now in |
| --- | --- | --- | --- |
| `assistant/README.md` | Product | What the assistant is for, asking in place, selectors | [assistant.md](assistant.md) |
| `assistant/agents-in-the-viewer.md` | Design | How any agent drives the viewer | [assistant.md](assistant.md) |
| `assistant/how-it-works.md` | Design | Runtime, permissions, providers and keys | [assistant.md](assistant.md) |
| `assistant/voice.md` | Product | Dictating comments and questions | [voice.md](voice.md) |
| `assistant/changing-code.md` | Design | *(Proposed)* Asking an agent to change code | [assistant.md](assistant.md) |
| `settings/README.md` | Design | One registry, layers, the file, the settings page | [configuration.md](configuration.md) |
| `settings/changing.md` | Reference | Commands and tools for settings, who may change what | [configuration.md](configuration.md) |
| `settings/agent-guidance.md` | Design | What agents are told, as configuration | [configuration.md](configuration.md) |
| `setup/README.md` | Product | What works out of the box | [zero-setup.md](zero-setup.md) |
| `setup/installation.md` | Design | Installation, browser pairing, the desktop window | [zero-setup.md](zero-setup.md) |
| `setup/daemon.md` | Design | The daemon's lifecycle | [zero-setup.md](zero-setup.md) |
| `setup/connecting-the-assistant.md` | Design | Connecting the assistant | [zero-setup.md](zero-setup.md) |

## Decisions and measurements

| Page | Kind | What it is for | Now in |
| --- | --- | --- | --- |
| `decisions/README.md` | Decision | Status of every decision, grouped by topic | [decisions.md](decisions.md) |
| `decisions/dNN-<name>.md` | Decision | One page per decision, D1 to D35 | [decisions.md](decisions.md) |
| `measurements/README.md` | Measurement | Summary of the MVP results, method | [measurements.md](measurements.md) |
| `measurements/<area>.md` | Measurement | One page per area: reading and search, scrolling, pointing and agent tools, navigation, navigation regressions, desktop, memory, misses | [measurements.md](measurements.md) |
