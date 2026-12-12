# Mockups

Three renditions of the main review screen. Each shows the same moment in the
same review, so the only thing that differs is the visual direction.

They are pictures for choosing a direction, not a specification. Where a mockup
and [ui.md](../ui.md) disagree, ui.md is right.

What every rendition shows:

- a blocking code review with two options set by the agent
- the reading list by priority, with files the agent did not list
- the file explorer with the open file revealed
- a highlighted diff with the pointer target on line 57
- a must-fix thread that the agent has claimed and replied to
- a comment being written, with the intent picker
- the agent's note for the open item
- an annotation left by the agent
- progress: items read, unlisted files, open must-fix threads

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

The three pages are generated from one script so that they share their content:

```sh
python3 docs/mockups/generate.py docs/mockups
```

The pages are 1440 by 900 and do not resize.
