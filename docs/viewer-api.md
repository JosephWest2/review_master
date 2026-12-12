# Viewer data

Use `owner(name, input)` from `/session.js` and read the JSON response. All calls are
POSTs to `/owner/{name}`, with the existing exact origin and paired session checks.
No GET serves code. Errors use the usual `{error:{code,message}}` envelope.

Both code calls take `review_id` and a positive `revision` from the review on screen.
The default comparison is that revision's submitted base, if any. To compare with
a previous revision instead, set `base_revision` to its number. Set it to null for
the head alone. A path is an exact UTF-8 key in these saved snapshots, never a path
to read from disk. Keep spaces, newlines, backslashes and Unicode as received.
Do not URL-decode paths or normalize Unicode. Symlinks are listed but cannot be
opened or traversed. The daemon accepts no browser-supplied repository, manifest,
object id or Git expression.

## file_tree

Optional inputs are `include` and `exclude` (Rust regular expressions matched against
the full relative path), `changed_only` (boolean), `offset` (zero-based, default 0)
and `limit` (1–4096, default 1024). A bad expression returns 400. A rename matches
either name. Exclusion wins.

The response has `comparison` (boolean), `notices`, `omitted` (base and head, each
with count and sample paths), `offset`, `total`, `next` (offset or null) and `files`
in path order. Each file has `path`, `previous` (old name or null), `status`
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
blank. A cell has `line`, `text`, `ending` (LF, CRLF or empty), `selected` and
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

## markdown

Send `{"text":"A **note**"}` for agent-authored text. The response is `{events:[...]}`.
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
The parser accepts up to 1 MiB of Markdown, 32,768 events and 2 MiB of expanded link
destinations per call. A larger request returns an error.
