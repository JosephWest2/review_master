# Viewer data

Use `owner(name, input)` from `/session.js` and read the JSON response. All calls are
POSTs to `/owner/{name}`, with the existing exact origin and paired session checks.
No GET serves code. Errors use the usual `{error:{code,message}}` envelope.

Tree, row, document, search and navigation requests share a snapshot selector. Use
`exploration_id` alone for an exploration, or `review_id` and a positive `revision`
for a review. A custom comparison in a review includes all three fields.
The default comparison is that revision's submitted base, if any. To compare with
a previous revision instead, set `base_revision` to its number. Set it to null for
the head alone. A path is an exact UTF-8 key in these saved snapshots, never a path
to read from disk. Keep spaces, newlines, backslashes and Unicode as received.
Do not URL-decode paths or normalize Unicode. Symlinks are listed but cannot be
opened or traversed. Reads use daemon-owned manifests and never capture a new snapshot.

## Opening and updating an exploration

- The explicit `explore` action takes an absolute `path` (directory or file) or `repo`,
  optional one-based `line`, and optional `at` and `compare` revision names. The result
  contains `exploration_id`. No review, response, Git ref or commit is created.
- To change selectors pass `from` containing the current snapshot selector. Omitted sides
  stay fixed. Use `compare: null` for no comparison or `restore` with a previous selector
  to restore its base. To keep a custom head and compare it with an earlier submission,
  use the review selector with `base_revision` as `restore`. Keep that number alongside
  the returned `exploration_id` in the review selector while the base matches. Comments
  on that side target the earlier revision's head directly, without `exploration_id`.
  `refs` takes a selector and returns current branch and tag names. The saved selection on
  each side is `requested_ref` when present, otherwise `requested`. This also works for
  expressions, deleted refs and snapshots saved before `requested_ref` was recorded.
- With `refresh: true`, only live working-tree sides are recaptured. The response has
  `unchanged: true` or a new id and `changed` indicating whether the file named by
  `watching` changed on either side. Submitted working trees stay frozen.
- `get_exploration` takes `exploration_id` and returns `repo`, `git`, the initial `target`,
  `revision` with the selected sides and repository items, `list_title`, `checks` and
  `threads`. Only reviews have response options and status. Use `inbox` for waiting reviews.
- `comment` accepts the same selector, anchor and body as in a review. Repository comments
  go out immediately. In a custom comparison include the review id and revision to attach
  the comment to the submission. To add a reading item while exploring, pass `repo` and
  `exploration_id` to `add_items` so the daemon checks the saved file.

## search

Send a selector and `text` (1–4096 bytes for a positive query). Optional flags are
`case_sensitive`, `word` (Unicode word boundaries) and `regex` (Rust regular expressions).
With `path`, results
cover every occurrence in file order, including base-only rows. Without it, results
cover one hit per matching line on the head. Optional `directory` is a relative directory
and `changed_only` limits results to changed files. `files_only` streams matching paths
for Contains. With `files_only` and no `path`, an optional `lacks` string (1–4096 bytes)
excludes files containing that literal, ignoring case. Omit `text` or leave it empty for
Lacks alone. Both filters use the same scan. Empty files can match Lacks. Snapshot
searches skip binary, unreadable, non-regular and oversized entries. Files present only
on the base are absent from these results.

Read newline-delimited JSON. Each `hits` batch holds objects with `path`, `side`, one-based
`line` and zero-based Unicode scalar offsets `start` and `end` (exclusive). Across files,
each object includes a short `preview`. For `files_only` each hit is instead a path string.
The final record contains `done: true`, `limited` and the number `skipped`. The limits are
100,000 occurrences within a file and 10,000 matching lines across files. Path-only
results have no hit cap. Cancel by aborting the request. A failure during streaming,
including the 30-second search deadline, ends the stream with an `error` string.

## file_tree

Optional inputs are `include` and `exclude` (Rust regular expressions matched against
the full relative path), `changed_only` (boolean), `offset` (zero-based, default 0)
and `limit` (1–4096, default 1024). A bad expression returns 400. A rename matches
either name. Exclusion wins.

The response has `comparison` (boolean), `notices`, `omitted` (base and head, each
with count and sample paths), `offset`, `total`, `unfiltered_total`, `next` (offset or null)
and `files` in path order. `total` counts paths matching the tree filters. `unfiltered_total`
counts the whole selected tree before filtering, including deletions in a comparison.
Each file has `path`, `previous` (old name or null), `status`
(Added, Deleted, Modified, Renamed or null), `items` (reading-list ids), `before`
and `after`. An entry on either side is null or `{id,mode,size}` with numeric Git
mode and byte size. An empty id means omitted bytes. Split paths at slash to build
directories and count non-null statuses under each directory. Deletions remain
visible and renames appear once at the new path. Without a comparison changed-only
has no effect. A page stops after 256 KiB of path bytes, including old names.

## file_rows

```json
{"review_id":"rv_1","revision":1,"path":"src/lib.rs","layout":"unified","limit":80,"lines":[[450,456]]}
```

- Supply the file's `path` (either name of a rename). Layout is `unified` by default,
  or `split`. The default shows the entire file. `changes_only:true` keeps changes
  and three lines of context on each side. With no comparison the viewer always
  gets plain head rows.
- `lines` (head) and `base_lines` are optional arrays of one-based inclusive line
  pairs, up to 256 total. They mark cells and locate the first selection. They do
  not cut the file into pieces. `offset` is a zero-based display row, defaulting to
  the first visible selection or zero. `limit` defaults to 128 and ranges from 1
  to 512. To prefetch the next item, request its first page with its ranges, then
  use `next` as the offset for the following page. Keep revision, comparison, path,
  layout, filter and ranges fixed while paging.

Set `marks:true` to also receive `marks:{changes,base,head}`. Each array contains
zero-based inclusive display-row intervals across the **entire** filtered layout.
`changes` marks changed rows. `base` and `head` mark the requested source ranges on
their respective sides. To locate one source line, omit `offset` and send just
`lines:[[n,n]]` or `base_lines:[[n,n]]`. Rows excluded by the filter have no
display position. A page stops after 256 KiB of cell text, counting both sides.
A row is always complete even when that takes the page over the threshold.

The response has `path`, `previous`, `status`, `before`, `after`, `comparison`,
`notices`, `offset`, `next`, `total` and `rows`. The counts are display rows after
layout and filtering. `base` and `head` metadata each have `language` (lowercase or
null for plain text), `lines` (source count) and `limit` (null, Size, Timeout or
Captures). Binary, Large and Submodule notices mean metadata only. InvalidUtf8
means replacement characters and no parsing. Empty text has zero rows.

A row has `base` and `head`, each null or a cell, and `changed` (boolean).
In unified layout draw head when present, otherwise base. Unchanged context has
both numbers in a comparison. In split layout draw both cells, leaving nulls
blank. A row with only a base cell includes `head_anchor` if the head has any lines.
It is the head line following the deletion, or the last line for a deletion at the
end of the file. It keeps the viewer in place when the comparison is hidden.
A cell has `line`, `text`, `ending` (LF, CRLF or empty), `selected` and
`tokens`. Each token is `[first,last,class]`, ordered and disjoint. Columns are
one-based inclusive Unicode scalar positions in text, including tabs as one
character. In JavaScript use scalar iteration, not UTF-16 indexing. Classes are
tree-sitter capture names such as `keyword`, `function.method` and `string`.
Use text nodes for all source, including unstyled gaps.

On changed lines the optional `words` field lists `[first,last]` ranges for
stronger emphasis within the line. It uses the same scalar columns as tokens.
Both layouts compare the lines paired in split view, even across page
boundaries. Identifiers, whitespace runs and individual punctuation marks
are compared separately. Unpaired lines and pairs over 8 KiB or 512 tokens
combined keep line-level highlighting only. Text and line endings stay intact.

## Opening a file with navigation

Set `navigation:true` on the first `file_rows` request for a file, including
prefetches. Leave it off for subsequent scroll pages. Check `response.ok` first.
Errors and ordinary pages still use JSON. A successful navigation page uses
`application/x-ndjson` with two newline-terminated UTF-8 records. Split the
decoded stream on newlines, since a network chunk can end anywhere.

1. The normal page above. Paint it immediately.
2. `{head,base}` with the whole file's links on each side, independent of row
   offset, layout and filters. Base is null without a comparison. Use `path`
   from the first record for head, and `previous ?? path` for base.

Each side is `{links,docs,candidates,scip,attachment,pending,incomplete,next}`.
Links are sorted by source position. A link has `line`, `columns:[first,last]`
and `answer`. Use the same
inclusive scalar coordinates as tokens. PHP variable names start after the dollar
sign. Look up the pointed name locally, with no request on pointer movement.
For a single jump, the target already includes the signature for hover.
`scip` is true when the file has answers from an attached index.
`attachment` is the opaque ID of this side's attached index, even for files
it doesn't cover, or null when there is no attachment. Each successful import
gets a new ID. Reopening the same index keeps its ID.

A `candidates` answer refers by zero-based `id` to a `matches` answer in the
page's `candidates` array. Expand it on receipt, before combining pages.
The order is the same for hover, Go and Peek. A point query returns the
expanded answer directly.
An optional `doc` on the link is a zero-based index into `docs`, an array of
plain text excerpts with line breaks. Each side and continuation page has its own array.
Resolve these indices before appending links. Repeated references share an
excerpt within a page. Its encoded size counts towards the page limit.
Use the target’s signature, optional container, path and line to build the card.
Style the original text locally. The excerpt supports simple Markdown and
JSDoc or Javadoc tags. Keep code spans and link destinations literal when
matching emphasis. A fence closes with the same character repeated at least
as many times as in the opener. Use the definition language or path to
distinguish PHPDoc from parameter tags that put the name first.
Create text nodes for all repository strings, including
HTML and link destinations. Showing a card needs no request. To peek,
open a separate row page at that target. History can retain the original review,
revision, comparison, side, path, source line and scroll position.

- `pending` means the side is indexing. The first record is usable even if links
  are still empty. Refresh with the links action below, replacing provisional
  answers. A first hover can advance a pending refresh. A key press uses the
  same links. An attached definition is usable immediately. An external
  answer may still resolve locally if the export omitted the defining file
  and the local declaration agrees with the indexed symbol. Show any supplied
  information and wait for the refreshed answer before treating the symbol
  as external.
- `incomplete` means the list may omit candidates. This is true while pending
  and can remain true if a reader or parser limit was hit or a source file
  contains NUL bytes or invalid UTF-8. Stop refreshing when pending clears.
  An unparsed file can still have attached links.
- `next` is null unless the reply reached 4 MiB or the 40 ms work slice for one
  side. Continue in the background with the links action and that identifier
  offset. Restart at zero if the index was rebuilt or `attachment` changes.
  Do not wait for continuation pages to paint the rows.

## navigation

Use the same snapshot selector as the file. For a review with a different comparison
chosen in the pickers, keep its `exploration_id` with the review id and revision.
Use `base_revision` only when no exploration is selected. Supply the
exact path on the chosen side, `head` or `base`. The path is looked up only in
that index. A missing or unindexed file gives empty results. A base lookup
without a comparison is an error.

```json
{"review_id":"rv_1","revision":1,"path":"src/lib.rs","side":"head","action":"definition","line":14,"column":7}
```

- `action:"links"` returns the side object above. Omit line and column. Optional
  `offset` starts at zero.
- `action:"definition"` returns `{pending,incomplete,attachment,columns,answer}` for a
  positive source line and column. The inclusive scalar `columns` cover the queried name, so a floating
  list can leave all its wrapped lines visible even before the file's links
  arrive. A position between names gives `none` and null `columns`.
- `action:"references"` takes the same point and returns the same envelope with
  syntactic uses, changed files first, or attached uses of that exact symbol,
  definitions first, with `excerpt` text and `kind:"declaration"` on definitions.
  When truncated, increase `offset` by the
  number received to page through uses. Reset paging when indexing finishes.
  Append a page only when its attachment ID and answer badge still match
  those of the first page. Otherwise keep the original results and tell the
  reader to run Where used again.

An answer's `kind` determines the action.

| kind | Fields and behaviour |
| --- | --- |
| `jump` | `badge`, `target`. Follow that location. |
| `matches` | `badge`, ordered `targets`, `truncated`. Show a list even for one target. Up to 64 per reply. Definition lists keep the top 64. |
| `candidates` | `id` in the page's list dictionary. Only present in file links. |
| `external` | Attached symbol with an `origin` and optional `signature` or link documentation. Show the information without offering a source jump. |
| `outside` | Show “Defined outside this repository” with the import's `statement`, `path` and `line`. Built-ins have a description and null path and line. Optional `reference` is a [bundled catalog](offline-reference.md) key such as `python.sum` or `statistics.mean`. Only use it on a settled, complete index. Unknown keys keep the outside message. Known keys provide a card and, where available, read-only source for Peek and Go to definition. |
| `none` | No known target. Show Unresolved on a known name and leave it without an underline. |

The reader displays `scoped` as Scoped and `resolved` as Resolved.
It labels `best_matches` as Possible definitions on the card and Best matches
on arrival, `syntactic` as Possible uses, `scip` as Definition or Multiple
definitions and `scip_uses` as Where used. The index format appears in the
status line. A location has `path`, `line`,
`columns` and `changed` (file in the comparison). Definitions can include `kind`,
`signature` and `container`. Render all strings as text. Locations
inherit the request's snapshot selector and side. Use `[[line,line]]`
in `lines` or `base_lines` for the shared location list. Keep the head and base
answer sets separate even for unchanged rows. A different import destination can
change an answer without changing the displayed file. A working-tree refresh gives
the client a new selector. Discard outstanding lookups and reopen the row stream
for that selector. Location lists retain the selector that produced them.

The viewer passes the last `indexes` counter to `events`. After a single change,
`index_repo` identifies the affected repository. If the viewer missed several
changes, it refreshes regardless of repository. Refreshing links invalidates
cached navigation answers while keeping rows, reading position and comparison intact.
Compare the refreshed side's attachment ID with the pinned answer, even if
**Where used** arrived before the file's first links. Dismiss the list only
when the IDs differ. The event may describe an index the viewer has already loaded.

## markdown

For agent-authored text send `{"text":"A **note**"}`. For a saved file send
the same snapshot selector and path as `file_rows`, plus `side`.

```json
{"review_id":"rv_1","revision":1,"path":"guide.md","side":"head"}
```

The viewer requests the first source page to choose the mode, then requests
Markdown only for a rendered file. Use `head` when present and `base` for a
deletion. Either name of a rename works. The daemon renders that whole side
from the unfiltered rows, independent of layout, page and selected ranges.
A missing side, a symlink or a Binary, Large, Submodule or InvalidUtf8 notice
returns 400. The viewer keeps Source available when rendering fails.

Both forms return `{events:[...]}`.
Events have `kind`, one-based inclusive source `lines`, and optional fields below.
Draw text literally. Nothing is HTML and no event requests a resource.
The renderer counts LF, CRLF and lone CR as one line break each and uses LF
in rendered code. For an exact source copy use `file_rows` and concatenate
each cell's `text` and `ending` on the chosen side.

- `start` and `end` name a `tag` from paragraph, h1–h6, quote, list, item, table,
  header, row, cell, emphasis, strong, strike, link and code_block. An ordered
  list has a numeric `start`. A link start can carry a `destination` for display
  alongside the label. It is inert text. Images reduce to their description.
- `text` and `code` carry `text`. Other kinds are `soft_break`, `break`, `rule`
  and `task` (with `checked`). Raw HTML is omitted.


A fenced code_block start can have `language` and `tokens` (an array of token lists,
one per line of the concatenated text events in that block). Highlighting uses up to
64 KiB of code and 500 ms per document. Outside that budget code stays plain.
For a Mermaid fence the first word of the info string matches `mermaid` without
regard to case. The start carries `"language": "mermaid"` and no tokens. Its
text events and source lines are unchanged. The reader can draw the diagram
locally or display the text directly.
The parser accepts up to 1 MiB of Markdown, 32,768 events and 2 MiB of expanded link
destinations per call. A larger request returns an error.
