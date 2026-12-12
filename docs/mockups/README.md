# Mockups

Pictures for choosing a direction, not a specification. Where a mockup and [ui.md](../ui.md)
disagree, ui.md is right.

## Round 2: variants of Workbench

The owner chose Workbench from round 1 and asked for changes
([D24](../decisions.md#d24-solid-code-a-plain-header-and-a-curated-reading-list)). Every screen in
this round has them:

- The code is solid. Threads, drafts and annotations are markers, and what they hold opens over
  the code.
- A strip at the right edge shows the whole file zoomed out, with a mark for each annotation
  (purple), comment (yellow), must-fix comment (red), question (teal) and resolved thread (grey).
  A draft is a dashed outline.
- There is no right panel.
- The header has the title, the mode and the answers, and nothing else.
- The file explorer shows every file, with changed ones marked. A dot shows which changed files
  are in the reading list.
- The reading list holds only what was put there. Nothing is added from the diff.

The screens differ in two things that are still open: how you move between reviews and
repositories, and where the note for the open item sits.

| Screen | Moving between reviews | The note | Markers |
| --- | --- | --- | --- |
| A1 | Two tabs at the top of the sidebar: *Reviews* and *This review* | Under the open item in the reading list | Left gutter |
| A2 | A list that is always shown, at the far left, and can collapse | One line above the code, which opens to the whole note | Right, beside the strip |
| A3 | The title is a button that drops the list | A card over the empty side of the code, which can be hidden | Left gutter |

### A1. Tabs on the sidebar

A thread is open over the code.

![A1](a1-sidebar-tabs.png)

[Open the page](a1-sidebar-tabs.html)

The *Reviews* tab lists what is waiting on you, the repositories you can explore, and the history.
Here the pointer is on an annotation marker, which previews it.

![A1 with the Reviews tab](a1-sidebar-tabs-reviews.png)

[Open the page](a1-sidebar-tabs-reviews.html)

### A2. Reviews always listed

A comment is being written.

![A2](a2-review-rail.png)

[Open the page](a2-review-rail.html)

### A3. The title is the switcher

The list is shown open.

![A3](a3-title-switcher.png)

[Open the page](a3-title-switcher.html)

### Exploring, with no review

The same screen with a repository open and no review. There are no answers in the header and
nothing to compare with. The reading list was made by an agent on request. The comment was left
for whichever agent works in the repository next.

![Exploring](a4-exploring.png)

[Open the page](a4-exploring.html)

## Round 1: three directions

Each shows the same moment in the same review, so the only thing that differs is the visual
direction. These predate D24, so they still show threads between lines, a right panel, header
counters and unlisted files.

## A. Workbench

Dense and dark, three fixed panes, unified diff. Everything is on screen at
once: progress counters in the header, keys in the footer, note and thread
summaries on the right.

![Workbench](a-workbench.png)

[Open the page](a-workbench.html)

## B. Paper

Light and spacious. The reading list is a column of cards that carry the
agent's notes. Split diff. Each option says what the agent will do when it is
chosen. Progress is one segmented bar.

![Paper](b-paper.png)

[Open the page](b-paper.html)

## C. Focus

The code takes the width. The item's note sits above the code, threads and
annotations are inline, and the response is a floating bar. The queue is a
strip of tabs along the top and a narrow rail shows where you are in the
reading list.

![Focus](c-focus.png)

[Open the page](c-focus.html)

## Changing them

Each round is generated from one script so that its screens share their content:

```sh
python3 docs/mockups/generate.py docs/mockups   # round 1
python3 docs/mockups/round2.py docs/mockups     # round 2
```

The pages are 1440 by 900 and do not resize.
