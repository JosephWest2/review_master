# Mockups

Pictures for choosing a direction, not a specification. Where a mockup and the client disagree,
the client is right.

The PNGs live in Git LFS. If a local image opens as a short text file, run
`git lfs install --local` and `git lfs pull` at the repository root. The HTML versions
can be opened directly.

## Round 4: a right panel that can be put away

The owner asked for the right panel back, as something that collapses
([D26](../decisions/reading.md#d26-a-right-panel-that-can-be-put-away)). Three things need a home: a chat
with the assistant, which can also write a reading list; the note for the open file; and the
summary of the whole review. Each screen puts them somewhere different.

| Screen | Summary of the review | Note for the open file | Assistant |
| --- | --- | --- | --- |
| C1 | Top of the panel | In the panel | In the panel |
| C2 | Drops from the title, with what each answer does | Under the open item in the reading list | The whole panel |
| C3 | First a card over the code, which the owner rejected. Now behind a *Summary* button in the header (C8) | One line above the code, kept by the owner | Panel put away |
| C4 (exploring) | None: there is no review | In the panel | In the panel |

### C1. Everything in the panel

With the list rail from round 3. Four columns leave the code the least room.

![C1](c1-panel-with-everything.png)

[Open the page](c1-panel-with-everything.html)

### C2. The panel is the assistant

No rail. The title is a button, shown open.

![C2](c2-chat-panel-summary-on-title.png)

[Open the page](c2-chat-panel-summary-on-title.html)

### C3. Both sides put away

The owner's reference so far ("getting close", 2026-12-11). The buttons at each end of the header
bring the panels back: the left one sits before the launcher button, the right one at the far
right.

![C3](c3-both-sides-put-away.png)

[Open the page](c3-both-sides-put-away.html)

The same arrangement with both sides open.

![C3 with both sides open](c5-c3-with-both-sides-open.png)

[Open the page](c5-c3-with-both-sides-open.html)

The second of the two pickers, open: a title, a search field, *None*, and the branch names. Two
small pickers replace "at review head 4b77, compared with review base 9c1e" in every screen of
this round
([D29](../decisions/reading.md#d29-a-compact-comparison-control-that-agents-can-set)).

![Comparison control open](c6-comparison-control-open.png)

[Open the page](c6-comparison-control-open.html)

### C7. The file filters, open

The switch between all files and changed files is gone from every screen of this round. In its
place is a *Filter* button, shown here with the original four filters on. The reader also has Lacks
([D30](../decisions/reading.md#d30-file-filters-in-the-explorer)).

![C7](c7-file-filters-open.png)

[Open the page](c7-file-filters-open.html)

### C8. The summary, open

A *Summary* button beside the answers shows and hides the summary. It opens at the top right,
over the assistant and part of the code, and leaves the header alone
([D26](../decisions/reading.md#d26-a-right-panel-that-can-be-put-away)). C3 and the screens after it
carry the button and no longer have the card over the code. The line above the code now holds
only the note and its expand control: the owner dropped "HIGH, 1 of 5" from it.

![C8](c8-summary-open.png)

[Open the page](c8-summary-open.html)

### C9. Sections the agent named

A reading list whose sections are the author's own, in place of high, medium and low
([D32](../decisions/reviews.md#d32-the-sections-of-a-reading-list-are-free-form)). There is one level
of sections, every item has a checkbox, and the eye in the header hides the items already
checked off. A first drawing had lists inside sections, which the owner did not want.

![C9](c9-free-form-sections.png)

[Open the page](c9-free-form-sections.html)

### C4. Exploring, with the assistant

The assistant has just written the reading list.

![C4](c4-exploring-with-the-assistant.png)

[Open the page](c4-exploring-with-the-assistant.html)

## Round 3: one list or a launcher, and plain boxes

After round 2 the owner dropped the sidebar tabs and asked to see two ways of moving between
reviews side by side ([D25](../decisions/reviews.md#d25-one-list-of-everything-and-plain-comment-and-question-boxes)).
Both keep everything from round 2. New in every screen: `c` opens a comment box and `q` a question
box, and neither has anything to choose. There is no must-fix colour any more.

### Option 1: one list

A rail at the far left holds everything in one list, newest first: reviews, questions from agents,
and repositories you are exploring. There are no sections. The filter field takes text, and
clicking a repository name on any item filters to it. *Blocking* is a toggle. Resolved items are
folded at the bottom. The rail collapses.

A comment box is open. The note is one line above the code and the markers are on the right.

![One list](b1-one-list.png)

[Open the page](b1-one-list.html)

Filtered to one repository, with the resolved items unfolded and *Resolve* showing on the item
under the pointer. A question box is open, with the assistant's answer. The note is under the open
item and the markers are on the left.

![Filtered, with a question](b2-filter-and-question.png)

[Open the page](b2-filter-and-question.html)

A repository being explored is one more item in the list. It leaves the list when you resolve it.

![Exploring in the list](b3-exploring-in-the-list.png)

[Open the page](b3-exploring-in-the-list.html)

### Option 2: a launcher

There is no rail. A button at the top left opens a launcher that takes the whole window, with
reviews on one side (open, then resolved) and repositories on the other. Exploring starts from
the repository list, so it does not need to be an item among the reviews.

![Launcher](b4-launcher.png)

[Open the page](b4-launcher.html)

The review screen that goes with it. The code gets the width the rail would have used.

![No rail](b5-no-rail.png)

[Open the page](b5-no-rail.html)

## Round 2: variants of Workbench

The owner chose Workbench from round 1 and asked for changes
([D24](../decisions/reading.md#d24-solid-code-a-plain-header-and-a-curated-reading-list)). Every screen in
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
python3 docs/mockups/round3.py docs/mockups     # round 3
python3 docs/mockups/round4.py docs/mockups     # round 4
```

The pages are 1440 by 900 and do not resize.
