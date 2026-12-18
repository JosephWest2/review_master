# Restructuring the documents

This is the plan for splitting the 15 documents in `docs/` (9,744 lines at `b7d8fa01`) into
short pages of one topic and one kind. Agents carry it out in groups, in parallel where they
can. The folder is a working plan and is deleted by the last group.

- **The layout** is in [the documents map](../README.md).
- **The writing rules** are in `AGENTS.md` under "Writing the documents".
- **The old-to-new map** has one file per old document, in [map/](map/). Every line of every
  document is in exactly one row, and no row boundary falls inside a sentence.
  [check-map.py](check-map.py) checks both.
- **The work groups and their order** are in [work.md](work.md).
- **The worked example** is in [example.md](example.md).
- **The owner's questions** are in [questions.md](questions.md).

## What is wrong now

Four things make the documents hard to read:

- **Pages mix topics.** `code-intelligence.md` covers the Git reader, diffs, highlighting,
  Markdown, navigation, the C++ and C# scope rules and the accuracy bar. `ui.md` mixes what a
  person sees with scroll timings and request flow.
- **Edge cases from review rounds are kept as prose.** Of the 548 lines of "Tier 0: the
  parser", 396 record review-round cases for one language each. The longest paragraph runs to
  107 lines, all of it C++. `measurements.md` has 308 lines of regression cases, most of which
  are now tests.
- **Text restates the code, and drifts from it.** The readers found paragraphs that contradict
  the code or a fixture, including the C++ lookup text in the worked example and a C# rule that
  a probe shows to be false. Examples in `mcp-api.md` lack fields that the schema requires.
  Behaviour that is built is still labelled "proposed".
- **The status of a statement is not clear.** Requirements, current behaviour, measurements and
  history sit side by side with nothing to tell them apart.

## Page kinds and limits

| Kind | Answers | Reader | Where |
| --- | --- | --- | --- |
| Product | What do I see, and what can I do? | The owner, a person using it | `overview.md`, `reviews/README.md`, `reading/`, `navigation/README.md`, `assistant/README.md`, `setup/README.md` |
| Design | How does this part work, and why? What must a change keep? | An agent changing it, the owner | `architecture.md`, `security.md`, `reviews/`, `code/`, `navigation/`, `assistant/`, `settings/`, `setup/` |
| Reference | What exactly do I call, and what comes back? | An agent, a client author | `agents/`, `reviews/events.md`, `settings/changing.md` |
| Language support | What does the reader get in this language? | The owner, an agent adding a construct | `parser-support.md`, `parser-support/` (#275) |
| Measurement | What was measured, when, on what, against which budget? | The owner, an agent checking a budget | `measurements/`, with budgets in `performance-budgets.md` |
| Decision | What was chosen, why, and what would change it? | The owner | `decisions/` |
| Plan | What is next, and what was planned before? | The owner | `roadmap.md`, `history/` |

A page stays under **250 lines** and a paragraph under **6 lines**. Within a product or design
page, present tense is what `main` does, *(proposed)* marks what is not built or not agreed, and
requirements sit under a `Requirements` heading with their reasons.

## What the text is worth

The readers classified every passage. The four categories are:

- **(a)** Needed, and not faster to get from the code, tests or fixtures.
- **(b)** A restatement of the implementation that will drift.
- **(c)** A record of edge cases from review rounds.
- **(d)** Superseded or duplicated elsewhere.

The figures come from the [map](map/).

| Document | Lines | (a) | (b) | (c) | (d) | Cut | Shortened | To language pages | Kept |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `code-intelligence.md` | 1,149 | 44% | 13% | 38% | 5% | 12 | 267 | 394 | 476 |
| `decisions.md` | 1,419 | 81% | 1% | 1% | 17% | 81 | 309 | 0 | 1029 |
| `mcp-api.md` | 1,348 | 57% | 18% | 19% | 6% | 18 | 729 | 0 | 601 |
| `measurements.md` | 1,123 | 39% | 0% | 46% | 15% | 61 | 607 | 120 | 335 |
| `ui.md` | 1,051 | 76% | 3% | 13% | 8% | 87 | 348 | 0 | 616 |
| `review-model.md` | 852 | 50% | 21% | 17% | 12% | 55 | 288 | 0 | 509 |
| `assistant.md` | 545 | 84% | 2% | 0% | 14% | 29 | 171 | 0 | 345 |
| `configuration.md` | 451 | 63% | 11% | 24% | 3% | 23 | 170 | 0 | 258 |
| `overview.md` | 431 | 60% | 4% | 0% | 36% | 21 | 66 | 0 | 344 |
| `offline-reference.md` | 341 | 33% | 67% | 0% | 0% | 0 | 10 | 234 | 97 |
| `zero-setup.md` | 319 | 49% | 27% | 9% | 15% | 23 | 147 | 0 | 149 |
| `roadmap.md` | 305 | 49% | 0% | 0% | 51% | 128 | 48 | 0 | 129 |
| `viewer-api.md` | 265 | 56% | 39% | 3% | 2% | 0 | 111 | 0 | 154 |
| `voice.md` | 103 | 88% | 0% | 0% | 12% | 0 | 12 | 0 | 91 |
| `extensibility.md` | 42 | 48% | 19% | 0% | 33% | 0 | 15 | 0 | 27 |
| **All** | **9,744** | **59%** | **11%** | **17%** | **12%** | **538** | **3,298** | **748** | **5,160** |

"Shortened" passages become a sentence or a table row, about a third of their length.
Passages for the language pages are mostly already covered by #275's entries, and only facts
the entries lack are added. Done this way, the documents outside the language pages fall from
9,744 lines to about **6,300, roughly a third less**. A correction round re-checked every cut
against one test: a cut stands only where a kept row, a test, a fixture or a #275 entry states the
same thing. That turned about half the cuts into shortened or kept rows. The largest cuts:

- **Tier 0 of `code-intelligence.md`:** 548 lines become about 100. The rest is per-language
  behaviour that #275's pages already state, or facts that go to #275's implementation notes.
- **Regression cases in `measurements.md`:** named tests hold the cases. Answers that are still
  lists, and cases with no test, stay as rows or go to #275's notes. Whether issue #47 may be the
  only home of the diagnostics is question Q9.
- **Duplication.** The same fact is often stated in two to four documents: the security rules,
  the connection table, the gate, the appearance settings, the viewer tools. Each keeps one home.
- **Request examples in `mcp-api.md`** that repeat the generated schema, and spike plans in
  `roadmap.md` that are history.

The owner doubts this text helps agents either. The readers' evidence supports that doubt for
categories (b) and (c), which are 28% of the lines. An agent changing navigation gets more from
a fixture, a named test and a language page row than from a paragraph that restates them, and
the paragraph is the part that drifted. What agents cannot get elsewhere is category (a): why a
mechanism exists, the rules across tools, limits an agent can reach, and the decisions.

Eight passages are the only statement of something that reads like a requirement, and eight
measurement passages have issue #47 as their only other home. None of them is cut. They wait for
the owner in [questions.md](questions.md).

## Fixtures, tests and prose

Once a fixture (#278) or a test checks an answer, it is the source of truth for that answer.
It runs, so it cannot drift silently. Prose that restates it is a competitor that loses. The
documents then say:

- **On the language support page:** the construct, what the reader gets in one cell, and the
  entry id that the fixture cites. The fixture's `known failure` marks and the page's
  **Wrong.** marks must agree. A pull request that changes one changes the other.
- **On the design page:** the general rule, once, such as "when the code gives more than one
  answer, a list". It is not repeated per language.
- **Nowhere:** the case-by-case sequence of how the code reaches the answer.

Fixtures express only navigation answers: jump, list, outside, nothing and plain text. Hover
text, licence notices and directives are checked by tests in
`crates/intelligence/tests/navigation.rs`. They follow the same rule through #275's
`*.doc.*` entries.

## How links survive the moves

There are about 350 links between the documents, and `scripts/check-diagrams` checks every
link and anchor. Moves made in different pull requests keep it passing in four ways:

1. **Old files become stubs.** When a group moves a document, the old file keeps every heading
   with its exact text, so every existing anchor still resolves. Under each heading is one line
   linking to where the text went. No group edits another group's links.
2. **Cross-group text waits in the stub.** A passage whose new page belongs to another group
   stays word for word under its old heading. Its map row has `mover` set to `G12`. No text
   leaves the documents before it has a new home.
3. **New pages link to old paths** for anything outside their own group. Those links go
   through the stubs and keep working.
4. **One final pass** (G12) makes the waiting moves, rewrites every link to its target, updates
   `AGENTS.md` and `README.md`, and deletes the stubs and this folder.

`overview.md` and `roadmap.md` are both old documents and new pages. G7 keeps the text that stays
under its old headings, and puts each moved heading, such as `Performance budgets` or `Security`,
in a closing section named `Moved` with a link to the text's new page. G12 removes that
section.

## Proving nothing was lost

Each group's pull request shows four things:

1. **Links.** `scripts/check-diagrams` passes, over subdirectories as well.
2. **Facts.** `scripts/docs-facts` (G0) compares the facts in the group's old documents, as
   they are on `main` when the group starts, with those in `docs/` after the change. Facts are
   headings, decision ids, code spans, numbers with units and table keys. A fact may go missing
   only from a row whose action is `cut-…`, `terse` or `move-language`, or whose mover is another
   group. The pull request lists every missing fact with its row and reason. A prototype is in
   [docs-facts.py](docs-facts.py).
3. **Size.** Every new page is under 250 lines, with paragraphs under 6 lines.
4. **Meaning.** A separate reviewer agent compares the map rows marked `keep` and `question`
   with their new text, so that requirements keep their wording and no proposal reads as built.

Line numbers in the map are at `b7d8fa01`. If an earlier pull request has shifted a document,
find each row by its `heading` and `first_words` columns. Text added after `b7d8fa01` has no
row. It takes the destination of the section it sits in, with action `keep`, and the group adds
it to the map as a new row in its pull request.

On a `cut-…` row, `destination` is where the surviving statement lives. For `cut-dup` that is
the copy that is kept, and the group checks that it is kept. For `cut-history` it is Git, and for
`cut-drift` it is the code or test named in `evidence`. A cut row moves no text.

## What `code-intelligence.md` becomes

The exact rows are in [map/code-intelligence.tsv](map/code-intelligence.tsv). In outline:

- **Stays as design.** These sections move whole into `code/` and `navigation/`:
  - Snapshots, content ids, diff, highlighting, Markdown rendering, positions and degraded
    cases.
  - Go to definition, what is computed when, and resolution steps 1–5.
  - "When it jumps and when it lists", member access and "More than one answer means a list".
  - Tier 1, Tier 2 and prior art.
  - Measuring it.
- **Moves to #275's language pages.** These are lines 255–267, 417–445, 474–491, 538–543,
  579–885, 898–906 and 1063–1071. They cover:
  - each language's scope rules: C++ 591–698, C# 699–767, JavaScript and TypeScript 793–885,
    Python 773–792;
  - which comments each language documents, and its directives;
  - the per-language import table.

  Each paragraph is checked against the entries named in its map row. A fact an entry lacks is
  added to that entry's notes. A fact that only describes how the code works is dropped, because
  the entry names the code and tests.
- **Superseded.** These are dropped, or corrected where they move:
  - Lines 274–281 describe folding and outlines as current. They are not built and move to the
    roadmap.
  - Lines 527–537 say the facts come from queries and that type relations are extracted. The
    code walks the tree and records type relations only for JavaScript and C#.
  - Step 3 of the resolution steps names Kotlin and Swift, which have no grammar. Step 4 claims
    path aliases and the Rust module tree.
  - Lines 602–676 read as C++ name lookup but describe condition classification. See the
    worked example.
  - The C# rule at lines 750–759 is incomplete. A parameterless method does win over an
    extension method, which a test checks, but with another direct overload (`Render()` and
    `Render(int)`) the reader gets a scoped list. The sentence stays, and the overload case is
    added.
  - Inside `int detail::Reader::run()`, `helper()` jumps to the global `helper`, not
    `Reader::helper`. This is a wrong jump that #275's wrong-answer page does not list yet; G11
    adds it.
  - The import table at lines 898–904 overstates coverage. #275's
    [disagreements](https://github.com/JosephWest2/review_master/pull/275) page lists these.
    The language pages state the corrected behaviour.
