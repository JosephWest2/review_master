# MVP measurements

In 40 fresh sessions, 39 review links painted within 500 ms. The slowest took
3.56 seconds. Once the code was on screen, pointing at a documented name
showed its description by the next frame in all 480 trials. No hover
requested a file or a definition.

| What we checked | What we saw |
| --- | --- |
| [Opening files and searching](#reading-search-and-scrolling) | Two prefetched files, six cold code files, six rendered documents and six searches exceeded their targets. |
| [Scrolling](#scrolling) | No missing rows in 1,440 samples. Five frames took more than 16 ms of processing. |
| [Pointing, comments and agent tools](#pointing-comments-and-agent-tools) | Nine of 480 pointer moves missed the first frame. All 160 comment openings and 120 location lists met their targets in these runs. |
| [Following a name](#navigation) | All 200 ready jumps started without a request. Fetched lists reached presentation in 41.2 ms at p95 on Git and 49.1 ms on Rust. Repeats sometimes exceeded 50 ms. |
| [Navigation accuracy](#navigation-accuracy) | Of 368 uses on changed lines, 172 jumped directly. All 172 reached the expected declaration. |
| [Submission and memory](#submission-and-memory) | All 40 submissions took less than a second. The idle daemon used about 29 MB on Git and 31 MB on Rust. |
| [Desktop and browser](#desktop-and-browser) | The Linux desktop window started in 245 ms at the median. The initial browser JavaScript compressed to under 50 KB. |

See [misses and next steps](#misses-and-next-steps) for the slow cases
and [navigation regression cases](#navigation-regression-cases) for the
wrong jumps that the upstream samples missed.

## Method

We measured Linux release builds during integration. The budget definitions are in
[the overview](overview.md#performance-budgets). The machine had an Intel Core
i5-13600KF with 14 cores and 20 logical CPUs, 31 GiB of usable RAM and NVMe storage
with Btrfs. It ran Linux 7.3.7, Git 2.56.1, Rust 1.95.0, Node 22.23.0, Electron 45.7.0
and Chrome 158.0.8127.107. Browser tests used a 1440 × 900 viewport at about 60 Hz.
Other builds, tests and disk activity sometimes overlapped. The figures describe
the tested machine. macOS CI exercises the workflows separately.

| Target size | Upstream commit | Files | With viewer fixtures |
| --- | --- | ---: | ---: |
| About 5,000 | [Git](https://github.com/git/git/commit/effcdde351a5f37d13f21ce6d2af9c61f156cfe6) | 4,879 | 4,882 |
| About 50,000 | [Rust 1.82](https://github.com/rust-lang/rust/commit/f6e511eec7342f59a25f7c0534f1dbea00d01b14) | 49,312 | 49,315 |

The viewer runs kept the upstream trees and added three controlled files to each.
The 5,000-line files used the start of Git's `builtin/pack-objects.c` and Rust's
`compiler/rustc_trait_selection/src/error_reporting/traits/suggestions.rs`.
The 20,000-line files contained repeated C or Rust functions. The Markdown file
had 500 headings and paragraphs on 2,000 lines. Submission measurements separately
added 20 files of 250 lines each to the original trees.

Times use **median / 95th percentile / maximum** in milliseconds unless stated
otherwise. The p95 uses the nearest rank. For keyboard jumps we use
the lower of the two middle samples for the median. Counts of misses use the raw values
before rounding. “Cold” starts with a fresh application cache. The operating
system's file cache was left alone. The browser measurements distinguish insertion
into the DOM, completed browser paint and frame presentation. None measures
physical display scanout.

### Repeating the checks

Run `make acceptance` for the installed workflow. Use
`RVW_MEASURE_CLIENT=1 make desktop-test` for a local rendering check on
generated files. The [navigation example](../crates/server/examples/navigation.rs)
takes a repository, a JSON file containing an array of positions, and optional
paths for whole-file resolution. After `make client`, one example for this checkout is

```sh
printf '[]\n' | cargo run --locked --release --example navigation -- . /dev/stdin crates/core/src/lib.rs
```

These checks use local fixtures. The figures below used the upstream commits,
added files and browser timings described here.

## Reading, search and scrolling

Each of 20 trials per repository started a fresh daemon, paired a new browser
profile, cleared the HTTP cache and followed a review link from a blank page.
The link target includes navigation and loading the client. The other opens start
at the reading-list click. Element Timing measures paint of actual content. The
prefetched files were `apply.c` and `compiler/rustc_lint_defs/src/builtin.rs`.
Before the click the test verified that the client had decoded 96 contiguous rows.
It checked that the click reused the initial request.

| Interaction | Target | Git | Rust | Misses, Git / Rust |
| --- | ---: | ---: | ---: | ---: |
| Open link, unloaded client | 500 ms | 197.05 / 423.20 / 3556.80 | 217.85 / 343.60 / 349.20 | 1 / 0 |
| Prefetched file | 50 ms | 19.30 / 44.80 / 51.20 | 19.50 / 39.60 / 76.20 | 1 / 1 |
| Cold 5,000-line file | 150 ms | 73.05 / 148.70 / 170.10 | 114.25 / 183.50 / 203.60 | 1 / 5 |
| Rendered Markdown | 150 ms | 71.00 / 130.50 / 163.70 | 112.80 / 192.00 / 210.30 | 1 / 5 |
| Mark in-file matches | 50 ms | 24.66 / 43.92 / 53.31 | 29.06 / 72.91 / 227.88 | 1 / 4 |
| First search result in snapshot | 200 ms | 60.90 / 82.20 / 93.00 | 93.75 / 135.30 / 720.30 | 0 / 1 |

**Where the time went.** On the slowest Git link, the client script finished
loading 18 ms into navigation. Requests for settings, events and the review
began within 28 ms. The review response finished at 2,624 ms. A second settings
request finished at 3,267 ms and the client read the review again. The source
request began at 3,335 ms. The browser painted the code at 3,556 ms.

On Rust the slowest in-file search took 228 ms. Its request began 3.8 ms
after input. The first byte arrived at 217.5 ms and the last at 226.7 ms.
The browser trace shows overlapping work but cannot assign the wait to a
particular operation in the daemon. See [the request timings](https://github.com/JosephWest2/review_master/issues/47)
and the separate [instrumented trials](#store-and-rendering-times-in-the-same-trials).

The in-file search test timed the last keystroke completing `fruit`, checked all 4,000 matches
and traced the highlighted cell's paint. Snapshot search used the first visible
preview for `struct`. A search with no hits can take longer because it reads to
the end. A separate **Contains** filter with no hits took 223 ms on Git and
733 ms on Rust.

Rendered Markdown uses one source page and one request for the snapshot document.
Source mode stays paged. A previous build fetched six source pages before
requesting the document. In [the Markdown comparison](https://github.com/JosephWest2/review_master/pull/57)
we alternated two builds for 20 cold openings each on both trees.

| Tree | Previous median / p95 | Single page median / p95 | Over 150 ms before / after |
| --- | ---: | ---: | ---: |
| Git | 107.10 / 139.90 | 56.30 / 113.00 | 1 / 0 |
| Rust | 121.70 / 172.80 | 74.85 / 255.40 | 4 / 2 |

Rust had fewer misses and a higher p95. In both late opens the document
request started after the budget had expired, at 157 and 170 ms. In a separate
run with viewer tools and concurrent builds, five of 20 opens on each tree
exceeded 150 ms with one page. The earlier path missed 11 on Git and ten on
Rust. Check store waits on the initial row request as well as parser time.

Streaming the completion record with the last search batch reduced p99 response
decoding from 42.3 to 5.5 ms across 800 searches per build. These diagnostics
measure different stages of the interactions.

**Variation between runs.** In a quieter series of 40 trials, only
one in-file search exceeded its budget. It took 183 ms, including 158 ms
to the first byte. All link, file, Markdown and snapshot search paint
times were within budget.

During a separate run alongside builds, four of 40 links, four prefetched
opens, nine cold code opens, eleven Markdown opens and eight in-file
searches ran late. On a 1,969 ms Rust link, the first review request
took 784 ms. A layout request ended at 1,415 ms and another review read
followed. The browser asked for source rows at 1,492 ms and received the
last byte at 1,919 ms. Another series had a 3.48 s Rust link and a
snapshot search over 200 ms.

### Store and rendering times in the same trials

A separate instrumented build recorded eight fresh trials per tree without
an artificial delay. The table pools the two trees. For 16 samples the
nearest-rank p95 is the maximum. Stage columns are medians in milliseconds.
Transaction time includes commit. Viewer work includes opening the reader,
preparing the page or scanning and sending search results. Some of these
operations overlap, and the medians do not add up to the paint time.

| Action | Paint median / maximum | Misses | Store queue | Transaction | Commit | Viewer work |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Review link | 189.70 / 316.80 | 0 | 37.15 | 28.69 | 27.93 | 70.40 |
| Cold source | 87.55 / 151.50 | 1 | 0.32 | 8.38 | 8.23 | 55.89 |
| Markdown | 83.20 / 216.90 | 1 | 2.77 | 13.03 | 12.67 | 38.38 |
| In-file search | 25.10 / 58.09 | 1 | 0.06 | 4.87 | 4.72 | 1.73 |

For links we timed the first review read, repository layout, second
review read and first source request. The initial events poll triggered
a refresh during all 16 opens. The second review read took 10.85 ms at
the median and 26 ms at most. Returning the store version with the
first review could let the viewer skip the second read when the snapshot
already covers the update. A real intervening change must still refresh
the pinned revision. The two settings calls have different jobs. One
loads the hover delay, the other the repository's comparison layout.

For Markdown we included both the first source page and the document.
On the slow Rust open the document request began after 114.9 ms.
Source preparation took 66.98 ms, rendering the document on the server
took 8.04 ms and the last change to the page took 44.1 ms to paint.
On the late Rust code open, preparing the page took 111.96 ms and waiting
for the store took 15.12 ms.

The late Git search spent 14.08 ms committing browser activity. Its
snapshot read waited in the queue for 16.45 ms, of which 16.36 ms
overlapped another commit. Scanning and sending 4,000 matches took
2.10 ms. Painting the change after the DOM update took 14.59 ms.
These runs give examples of delay at different stages. The earlier
unmodified runs lack the server timing needed to attribute their misses.

### Scrolling

Three traces per tree each moved 180 pixels per frame for 240 frames. We checked
for missing visible rows after each move and when the scroll handler ran.
Main-thread processing includes event work, layout and paint. Presentation
also includes the compositor and display scheduling. Each run has 239
successive display intervals. One interval on Git lacked a presentation
timestamp and is excluded from the interval figures. We have all 720
processing and visible-row samples on each tree.

| Scroll measurement | Git | Rust |
| --- | ---: | ---: |
| Main-thread processing | 2.90 / 9.57 / 25.23 | 3.16 / 9.68 / 18.94 |
| Presentation interval | 16.74 / 21.09 / 49.08 | 16.68 / 21.87 / 39.76 |
| Intervals over 16 ms | 469 of 716 | 485 of 717 |
| Animation frame interval | 16.70 / 16.73 / 33.40 | 16.70 / 16.80 / 33.40 |

| Scroll check | Git | Rust |
| --- | ---: | ---: |
| Processing over 16 ms | 2 of 720 | 3 of 720 |
| Gaps after moving | 0 of 720 | 0 of 720 |
| Gaps at the handler | 0 of 720 | 0 of 720 |

**Delayed pages.** In a controlled test we held two responses for 500 ms each
while scrolling down 240 times and back. Before the viewer read a page ahead,
each tree had 16 gaps, including seven blank frames. Reading one page ahead eliminated
all gaps on those runs. The trip required seven page requests in place of six.
The maximum number of mounted rows remained 61. The file still opened with the
same number of requests.

In a separate run during builds, a third, unmodified request for Rust took
1,195 ms to receive headers. The viewer exhausted the buffer, with missing
rows after 44 of the 480 movements. That trace includes the two 500 ms holds.
The first gap started at row 1,632 before the second hold. Response timing
alone does not identify the cause of the long wait.

We then timed the store during eight trips without the artificial delays.
All 3,840 movements showed the expected rows. For 56 subsequent requests,
the browser received headers in 6.55 / 11.30 / 12.90 ms. The portions that
overlapped SQLite commits were 4.50 / 9.71 / 11.07 ms.

**Sustained scrolling.** After two screens of continuous movement the viewer
now reads up to two pages ahead. A pause of over 100 ms, a large jump or a
reversal resets the distance. Holding just the reply at offset 1,632 for
1,200 ms gave 29 gaps per tree with one page of lead and zero with two. An
uncached reverse trip went from 28 gaps to zero. The trip down and back
needed eight requests, one more per tree. The extra reply cost 69 KB on Git
and 94 KB on Rust. Median growth of the JavaScript heap increased by 0.10
and 0.14 MiB. At most 61 rows were mounted in both builds. The extra lead
did not change the number of requests when opening a file or jumping.

A reverse trip during competing builds had three gaps with a 1,200 ms delay.
Four repeats passed. Measured delays on two instrumented repeats were between
1,206 and 1,207 ms.

Holding a decoded page isolates delivery timing. It does not reproduce the
effect of competing writes on every request. Faster scrolling, consecutive
delays or pages shortened by the byte limit can still exhaust the buffer.

An earlier harness waited for a network completion event even after the viewer
had decoded the rows. Three attempts hit its 35-second timeout. A separate trace
showed the browser canceling the stream at the end of the navigation record while
the file opened from cache in 15.3 ms. The table uses a fresh series of 40 complete
trials with the decoded-row check. The earlier attempts are excluded from that series.

## Pointing, comments and agent tools

These traces used the same 20,000-line files. Each move changed the active line.
Each press of `c` opened a fresh comment, checked its location and closed it with
Escape. For both operations the clock runs from browser event dispatch through
the first paint containing the change. A long-lived MCP connection sent three
locations and their reasons with `show`. Its clock runs from writing the tool call
to painting all three reasons in the paired window. No model was involved.

| Settled viewer | Samples per tree | Target | Git | Rust |
| --- | ---: | --- | ---: | ---: |
| Pointer movement | 120 | Next frame, no request | 1.45 / 5.29 / 19.42 | 1.30 / 1.47 / 1.73 |
| Comment blurb | 40 | Next frame | 11.64 / 17.64 / 28.64 | 8.39 / 15.27 / 15.77 |
| MCP location list | 30 | 100 ms | 18.20 / 33.39 / 47.21 | 13.88 / 21.25 / 47.47 |

We repeated the checks during startup. Across both runs, 471 of 480
pointer moves and all 160 comment openings painted on the first traced frame.
All nine late pointer updates occurred in the settled Git run. Counting from
dispatch, one pointer update and four comment openings took longer than
16.67 ms. Including the wait for dispatch, 151 moves and six comments
exceeded that interval.

All 120 MCP lists painted within 100 ms, with a maximum of 81.39 ms.
Each sweep sent one context update after the pointer stopped. No move
issued a location or definition request. Five file-tree page requests
overlapped the early Rust sweep. The tree loads up to 4,096 entries at
a time. Rust needed 13 pages both with and without that overlap.

**Reading documentation.** We pointed at calls to two documented functions
in a separate 20,000-line JavaScript fixture. In split view the two sides
had different descriptions. At the default delay, all 120 moves in each
layout and width showed the right name and description by the next
animation frame. No move requested navigation data, file rows or the file
tree. The regular event polls continued.

The times below start at pointer dispatch. We checked the card by the
first animation frame and measured paint and presentation separately
using Chromium's Element Timing API.

| Layout | Window width | Card | Paint | Presentation |
| --- | ---: | --- | ---: | ---: |
| Unified | 1,440 px | Beside | 1.7 / 5.1 / 7.4 | 8.0 / 17.0 / 19.9 |
| Unified | 600 px | Above | 1.4 / 3.6 / 5.4 | 7.3 / 14.0 / 18.7 |
| Split | 2,160 px | Beside | 2.6 / 7.0 / 8.5 | 22.5 / 27.7 / 39.0 |
| Split | 600 px | Above | 1.5 / 3.4 / 5.9 | 6.7 / 14.5 / 18.4 |

With the other test suites finished, we repeated the 480 moves.
Every card was ready by the next animation frame, again with no hover
requests. Paint p95 ranged from 4.7 to 6.2 ms and presentation p95
from 17.7 to 26.2 ms. In the wide split view the median interval between
paint and presentation was 19.9 ms. A card can be ready for the next
frame and still take more than 16.7 ms to appear. To investigate this
variation, trace browser composition and presentation alongside the
pointer handler in a foreground window ([#47](https://github.com/JosephWest2/review_master/issues/47)).

The two pages of navigation data for 20,004 uses in the unified view grew
from 4,699,651 to 4,859,907 bytes. The viewer reuses the text for repeated
names on the same page.

**Formatted documentation (#192).** We alternated between two calls with
different Markdown and JSDoc comments in a TypeScript file with 4,986 calls.
In each Linux reader and width, all 120 moves had the right underline,
colored function name and documentation by the next animation frame.
The readers made no hover requests. These times in milliseconds cover
pointer dispatch through synchronous layout, excluding presentation.

| Reader | Width | Previous p95 | Formatted p95 | Formatted maximum |
| --- | ---: | ---: | ---: | ---: |
| Chrome | 1,440 px | 4.4 | 5.1 | 9.9 |
| Chrome | 560 px | 3.3 | 7.4 | 14.4 |
| Packaged Electron | 1,440 px | 3.5 | 6.2 | 8.6 |
| Packaged Electron | 560 px | 4.1 | 3.8 | 7.8 |

After clipping an overflowing fenced example we repeated the 480 moves.
All cards were ready at the next frame, again without requests. The four
p95 times ranged from 1.9 to 5.5 ms. The slowest move took 18.2 ms in
wide Chrome, longer than one 60 Hz refresh interval.

The single navigation page for 4,995 links grew from 1,135,462 to
1,135,470 bytes. The two shared excerpts account for all eight extra bytes.
The startup JavaScript bundle grew from 59,374 to 61,443 bytes with gzip
level 9. The separate session script added 796 bytes in both builds.
Across five alternating launches per build with fresh profiles, median time
from launching Electron to the first visible client element went from
421 to 440 ms. Other builds and tests shared the machine. Individual
launches ranged from 352 to 920 ms, so these runs cannot establish the
startup cost of formatting.

For 5,000 small TypeScript files containing an exported class with one or
two decorators, we measured parsing and insertion into an empty index.
We alternated four placements of a comment or blank line. Before checking
the gaps around decorators, 1,250 of 5,000 lookups returned the right
excerpt or correctly omitted it. Afterward, all 5,000 did. Median time across five
runs rose from 103.5 to 115.7 ms. This synthetic test excludes file I/O.

A second set of 5,000 TypeScript files used default exports of ordinary
functions, async functions and both forms of generator. We placed comments
or blank lines between the export and the function. The number of correct
excerpts or omissions rose from 1,250 to 5,000. Every link still reached
its declaration. Across ten runs per build, the median time to parse and
index those files in memory was 62.5 ms before the fix and 64.5 ms after.

In a third set of 5,000 TypeScript files, each statement declared two
variables. The second either had its own leading comment or had none.
Previously all 5,000 uses inherited the first variable’s comment. After
the fix all 5,000 showed the right excerpt or left it out. The median
time to parse and index the files in memory was 77.9 ms before the fix
and 81.4 ms after, with ten runs per build.

A fourth set used 5,000 small C and C++ files with grouped variables,
arrays, prototypes and type aliases. We checked what a reader would see
on the later names, including where a blank line should leave the card
without an excerpt. Correct excerpts or omissions rose from 312 to 5,000.
Across ten runs per build, median parsing and indexing time in memory
rose from 177.9 to 181.7 ms.

A separate set put a comment or blank line inside a C or C++ declaration,
including between a pointer and its name or a return type and a function
definition. We also used line breaks that kept the earlier comment
attached. Correct excerpts or omissions rose from 1,000 to 5,000.
Across ten runs per build, median parsing and indexing time in memory
rose from 154.4 to 166.6 ms.

We also tested 5,000 C and C++ files with comments and blank lines
among type specifiers and in the middle of a list of aliases. The
description belonged to the current name, stayed with an earlier one,
or ended at a blank line. Correct excerpts or omissions rose from 1,000
to 5,000. The median time to parse and index them in memory was
178.0 ms before and 190.2 ms after across ten runs per build.

In a separate 5,000-line file we verified 4,968 calls to imported names.
Two batches of 100 resolutions took 1.338 and 1.276 ms at p95 with documentation
and 1.358 and 1.301 ms without it. The symbol size estimate for 5,000 synthetic
modules grew by 163,890 bytes.

We also tried 1,000 imports with distinct long descriptions and
21,000 calls in one JavaScript file. The descriptions differed across
revisions. At two widths each side used two to four navigation pages
and 6.16 to 7.06 MB in total. The viewer receives a separate set of
excerpts with each page. Every call referred to the right excerpt on
its own side, including across page boundaries. All 24 sampled cards
showed the expected text in split view. A file with 2,000 imports
exceeded the 1,024-import limit. The viewer reported incomplete coverage.

We inspected the 43 function and method declarations reached by direct
jumps in the [navigation samples](#navigation). Nineteen had an attached
comment or Python docstring. All 19 had excerpts. Three more functions
in Express had a JSDoc block separated from the declaration by one
blank line. Under the [attachment rules](code-intelligence.md#tier-0-the-parser),
the reader showed only the signature and provenance for those functions.
The other 21 had no adjacent documentation.

Across all symbol kinds, 50 of 288 direct jumps at 566 distinct positions
had an excerpt. Eighteen of those 50 jumps stayed in the file and 32
crossed files. The 41 distinct excerpts matched the corresponding comments
or docstrings in the saved source. All 100 hovers at two widths showed the
expected text. At 1,500 CSS pixels, 34 fit beside the code and 16 used the
compact layout. At 560 pixels, all 50 used the compact layout. Repeating
the hover sent no navigation or file requests.

We also pointed at a local TypeScript call while the Rust tree was still
indexing. Each fresh session added one small file to the 49,312 upstream
files. We timed the first card insertion from the appearance of the
underline. With a 500 ms delay, the original card disappeared and returned
four times as the same answer arrived. With a 2,500 ms delay it first
appeared at 8,238 ms. After the fix the card appeared once at 500 ms
and 2,501 ms respectively and stayed visible. These are single trials
for each setting. A separate replay checked that new text replaces the
old description and that moving to another occurrence restarts the delay.

Two timing cases could hide the card while the pointer stayed on a name.
A scroll event sometimes arrived after the pointer had reached the new
position. With wrapping on, the viewer also adjusted the scroll offset
as it learned the heights of rows above the name. We held those rows for
530 ms in Flask, Json.NET and Laravel. Eleven of 12 cards went missing
before the adjustment fix. All 12 stayed visible afterward. The installed
test also checks that scrolling away hides the card. In split view
a long line can scroll sideways independently. We checked both axes,
two layouts, and delays of zero and 300 ms. Pointing at the new position
kept the card visible and scrolling farther dismissed it.

With a separate horizontal scrollbar for each line, a late scroll event
from another line hid the card in 20 of 20 trials in Chromium and 20 of
20 in the installed application. Six more cases with a 300 ms delay lost
the card as well. All 46 cards stayed visible after the fix. At 580 and
1,320 pixels, scrolling the pointed line from one name to another also
moved peek to the new name in both layouts. The viewer now tracks which
cell scrolled even during a one-pixel drag. With that drag, all eight
scrolls in each client used to leave the card visible. The four controls
per client passed without dragging. After the fix the browser passed all
12 cases. One desktop window closed during a concurrent test. Both
standalone repeats passed all 12 cases.

A card could also cover code when the rows above the name arrived late.
We held those rows back, pointed at a name or selected it with the
keyboard, then released the rows. Placement was stale in 25 of 49
pointer cases and 12 of 16 keyboard cases. After the fix, all 65 cases
passed. The card moved to keep a gap of 16 pixels or switched to the
compact layout when the code took up too much room. Dismissed cards
stayed hidden.

A smaller scroll could expose a longer line without adding or removing
rendered rows. We scrolled 16 pixels and moved the pointer with the name.
The card covered the newly visible text in six of six trials in Chromium
and six of six in the installed app. After the fix all 12 passed. We
also compared the position after scrolling to the position after leaving
and pointing again. Across 49 cases with both layouts, both scroll axes
and two delay settings, mismatches fell from 29 to zero.

Other runs did miss frames and tool deadlines. One had three late
pointer updates on Git. Another had a 1,549.63 ms Git list at startup
with 1,512.70 ms to the tool reply. Two lists in a third run took
292 and 1,015 ms.

**Concurrent builds.** In another integrated run, six of 120 location lists
missed 100 ms. The slowest took 404 ms, including 272 ms through the tool reply.
A separate diagnostic aligned the store's SQLite commits with 80 calls per tree.
Git had no misses and Rust had five. For the three slowest calls, commits
overlapped 603 of 622 ms, 466 of 478 ms and 428 of 435 ms. The measurements
show where requests can queue. They do not establish a common cause for every
slow call. See [issue #47](https://github.com/JosephWest2/review_master/issues/47).

## Navigation

For the two index sizes each of 20 fresh processes built an index, then resolved
all identifiers in the 5,000-line excerpt. The computation covers 7,437 identifiers
in C and 9,567 in Rust. Rows arrive before navigation answers. The browser could
paint and accept input while indexing continued.

| Operation | Target | Git | Rust |
| --- | ---: | ---: | ---: |
| Build index, seconds | 10 / 90 s | 1.68 / 3.46 / 3.54 | 7.01 / 8.77 / 10.83 |
| Resolve whole file | 20 ms | 9.73 / 13.33 / 21.01 | 5.03 / 7.44 / 7.83 |
| Resolve and encode | — | 11.42 / 16.13 / 28.31 | 6.52 / 10.05 / 10.30 |
| Ready jump, key to DOM | Next frame | 1.50 / 5.20 / 13.00 | 1.30 / 4.50 / 7.10 |
| Fetched list, key to paint | 50 ms p95 | 31.80 / 32.70 / 60.30 | 30.10 / 35.40 / 89.20 |
| Fetched list, key to presentation | 50 ms p95 | 36.70 / 41.20 / 67.20 | 36.50 / 49.10 / 108.90 |

The browser used `g` on real names in Git's `revision.c` and Rust's `late.rs` on
the original trees. There were 100 ready and 100 fetched lookups on each. All
ready jumps started locally, with zero requests. The ready figure ends at the
first DOM change. Each fetched lookup sent one definition request and displayed
a ranked list. Presentation includes the next display opportunity.
Fetched lists met the 50 ms p95 target on both trees. The slowest presentation
took 108.9 ms on Rust. In the preceding integrated run, presentation at p95
took 71.8 ms on Git and 48.8 ms on Rust. Its slowest Git list took 488.8 ms to
present, including 473.4 ms between sending the request and receiving the
response.

Two further runs on the [navigation branch](https://github.com/JosephWest2/review_master/pull/51)
used the same 100 ready and 100 fetched lookups per tree. None of the 400
ready jumps sent a request. Fetched lists reached presentation at p95 in
45.1 ms on Git and 58.3 ms on Rust. The repeat missed the target on both
trees at 53.7 and 89.5 ms. Paint alone took 45.6 and 80.6 ms at p95 on
that repeat.

**When the key is pressed.** A separate Git control had all 100 responses within
12.2 ms and all paints within 33.1 ms. Yet 47 presentations took over 50 ms.
In a second control we randomized the order of 50 pairs of keypresses.
One followed the underline immediately and the other waited 55 to 165 ms.
Timing began on keydown in both cases. The immediate action reached the screen
later in 48 pairs, by 14.6 ms at the median, even though its response arrived
0.5 ms sooner. Time grew between the response and JavaScript handling it, and
between changing the page and painting it.

On a combined build both repositories together had one presentation over
50 ms and no paints over 50 ms in 400 lookups with varied timing. We keep the
immediate schedule in the main table to expose the delay. See
[issue #47](https://github.com/JosephWest2/review_master/issues/47).

During a separate run alongside builds, a Rust lookup took 7.73 seconds
to present. The interval from sending the request to receiving the
response accounted for 7.71 seconds. The p95 was still 41.6 ms for that
set of 100 calls. In another run the p95 reached 585.8 ms on Git and
53.2 ms on Rust. These measurements show both occasional stalls and
longer periods of slow responses. They do not identify one cause.

**Where the time went.** In a separate instrumented release we matched
requests to store transactions and measured 100 fetched lists per repository
and schedule. The second schedule varied the pause after underlining from
0 to 22 ms. Both timings start at keydown. The trials ran consecutively and
the machine load varied, so the rows cannot isolate the effect of the pause.

| Schedule | Presentation, median / p95 / max in ms | Over 50 ms | Over 100 ms |
| --- | ---: | ---: | ---: |
| Rust, immediate | 51.1 / 53.4 / 53.8 | 75 | 0 |
| Git, immediate | 37.3 / 39.5 / 72.1 | 2 | 0 |
| Git, varied | 33.3 / 889.0 / 1,334.1 | 24 | 11 |
| Rust, varied | 25.2 / 36.3 / 40.5 | 0 | 0 |

In the slowest Git lookup, 1,298.28 ms of queue time overlapped another
store commit and 18.95 ms went to the lookup's own commits. Together those
intervals accounted for more than 80% of the elapsed time in each of the 11
lookups over 100 ms. On Rust with immediate input, all requests returned
headers to JavaScript within 25 ms and all results painted within 34.3 ms.
Presentation alone pushed 75 over the target. All 400 ready jumps again
needed no request. See [issue #47](https://github.com/JosephWest2/review_master/issues/47).

**Closing one list and opening the next.** Under concurrent build load,
350 of another 400 fetched lists took more than 50 ms to present. In
373 cases the lookup waited in the store queue while a viewer-state
update was committing. In 104 cases the lookup's own activity commit
alone took over 50 ms. The two groups overlap.

We repeated the same lookup in pairs, randomizing whether to press
`g` immediately or 225 ms after the underline appeared. Timing starts at
keydown. In two runs of 100 pairs each, the immediate request waited
during a viewer-state commit 87 and 88 times respectively. None of the
200 requests after a pause saw this wait. In a separate test we pressed
`g` immediately every time. We saw the wait on 28 of 50 rapid repeats
after clicking Close, and on none of 50 after activating Close by keyboard.
A lookup after a pause still took 1,029 ms, including 1,002 ms committing
its own activity. Test whether combining activity updates can avoid
synchronous writes while preserving expiry and the order of feedback.
[Issue #47](https://github.com/JosephWest2/review_master/issues/47)
has the timing distributions and controls.

### Offline Rust method cards

We compared Linux release builds before and after adding the
[`chars()` and `count()` cards](offline-reference.md) in 20 pairs of fresh
processes, alternating which build ran first. All 5,000 Rust files indexed.
Each of 4,999 files had a distinct function calling `name.chars().count()`
on an `&str` parameter. The last file had 4,998 such calls in one function,
for 5,000 lines and 14,997 identifiers.

| Operation | Budget | Before, median / p95 / max in ms | With cards, median / p95 / max in ms |
| --- | ---: | ---: | ---: |
| Cold index | 10 s | 160.40 / 172.90 / 180.05 | 158.65 / 167.68 / 169.84 |
| Resolve all identifiers | 20 ms | 1.18 / 1.33 / 1.36 | 3.04 / 3.15 / 3.15 |
| Resolve and encode links | — | 3.06 / 3.24 / 3.34 | 5.79 / 5.91 / 6.07 |

In five fresh runs on each upstream fixture above, median cold indexing
took 1.06 s on Git and 5.54 s on Rust. Median whole-file resolution took
5.50 and 3.78 ms respectively. Both builds reported 20 skipped Rust files,
so the large Rust snapshot withholds offline cards. The estimated index
size rose by 386,540 bytes to 1,060,011,419 bytes, below the 1 GiB limit.

In Chrome we alternated between the two methods in the 5,000-line Rust
example, with the card delay set to zero. We made 120 moves in each view
at a height of 900 pixels. The unified review was 1,440 pixels wide, the
split reviews were 2,120 and 1,440 pixels wide and the exploration was
610 pixels wide. All 480 underlines and cards were in place on the first
animation frame, including 240 compact cards. Element Timing measured
2.1 / 4.2 / 6.0 ms to paint and 9.3 / 22.1 / 28.5 ms to presentation.
No pointer move fetched data. Event polling continued, and the live
exploration refreshed every 2.5 seconds both at rest and during movement.
The viewer reported its location after movement stopped.

We checked 47 synthetic pairs covering included modules, linked targets
and inherited Cargo settings. Each pair changed one saved path outside
the file with the calls. Of 188 calls, 101 used the standard methods.
Checking these paths and settings reduced incorrect cards from 50 to zero.
The reader also withheld 55 genuine cards, up from 25. An uncertain
prelude can hide `chars` even when only `count` differs.

In 20 alternating pairs of Linux release runs per 5,000-file snapshot,
median cold indexing went from 192 to 198 ms with 4,995 candidate binaries
under a linked directory and from 235 to 228 ms with 4,997 modules declared
by an included file. Neither snapshot had skipped files.

We checked both methods on both sides of 102 comparisons covering
declared targets, included files and inner attributes. Rust 1.95 ran the
fixtures separately from the reader. Of 408 calls, 196 used the standard
methods. Checking the target layouts and recovering spaced attributes
reduced incorrect cards from 98 to zero and missed standard cards from
six to zero. On 39 earlier comparisons the results stayed the same.
The reader showed 31 of 81 genuine cards and none for the 75 other calls.

Four more comparisons used a binary named after its package with the
edition set to 2015 or left out. The reader withheld all eight genuine
cards on the sides where an ignored `src/main.rs` could take precedence
over the saved binary. With an explicit path it showed all eight.

We alternated Linux release builds in 20 fresh process pairs for each
of two 5,000-file snapshots. One declared 4,998 binaries split evenly
between the two layouts, each with a nested comment between `#!` and
`[`. Median cold indexing rose from 145.7 to 171.0 ms, with a p95 of
199.5 ms. The estimated index grew by 239,904 bytes. On ordinary Rust
files the median went from 132.2 to 129.3 ms, with a p95 of 152.0 ms.
In five pairs at 50,000 files the new median was 812.0 ms and the
maximum was 864.1 ms. All runs of the updated reader resolved 14,997
links in the 5,000-line file in under 6 ms and returned all 9,996
method cards. No files were skipped.

We ran the four pointer tests twice in each reader. All 1,920
moves showed the right underline and card at the next animation frame,
including 960 compact placements. Only event polling and scheduled
exploration refreshes sent requests. Element Timing reported all 960
moves in Chrome and 926 in Electron. At p95, paint took 3.3 ms in
Chrome and 2.5 ms in Electron. Presentation took 22.5 and 14.4 ms
respectively. A 390 ms delay took 390.9 to 391.2 ms, including after
moving from one method to the other.

### Declared Rust receivers

At rust-analyzer `6b2e67779572`, `self.global_state.respond(response)` on
line 66 of `handlers/dispatch.rs` linked to `GlobalState::respond` on line 592
of `global_state.rs`. We tested the original tree and a copy without the
eight-byte parser fixture that contains NUL. File links and explicit lookup
agreed on both trees. The 986 names in the file included 408 jumps, up from
400 before receiver lookup. Each ready batch grew by 1,944 bytes, to 150,524
and 150,525 bytes of uncompressed JSON respectively.

All 3,726 earlier method jumps kept their destinations on each tree.
Receiver lookup added 249 across 58 files, including all eight calls
to `respond` in `dispatch.rs`. Checking qualified macros returned two
calls to `builder` to their original ranked lists. The original tree
still had zero built-in references and the complete tree kept all 667.
Explicit lookup agreed with the file links at every method jump. We
checked individual examples against the source.

We compiled 136 small Rust examples covering method access, receiver
order, imports, shadowing, macros, conditional methods, shared files,
Cargo targets, editions and missing sources. Of the 38 calls returned to
lists, 31 had jumped to the wrong method and seven had two valid owners.
All 115 lists had the same locations in the same order as before receiver
lookup. The other 21 calls identified the expected declaration. Another
15 examples checked aliases for `include!`, misleading directory names
and alternative crate roots. Those kept 13 lists and two direct answers.

Chrome and installed Electron each exercised `g` and `v` on both sides of
all 151 comparisons. Per reader, 46 jumps and 46 previews reused the
declaration. Each of the 512 list actions fetched one answer. No hover
requested rows or navigation.

In the real example each reader ran 25 timed hovers per comparison side
and 20 in unified view, repeated on a second revision, plus 25 in each
exploration. All 380 hovers showed the highlight and card by the next
animation frame with zero row or navigation requests. The card appeared
in the DOM in 1.0 ms at p95 in both readers.
All 96 cached `g` actions started on the selected side by the next frame
without a request. Key to DOM change took 2.4 ms in Chrome and 2.5 ms
in Electron at p95.
Adding a doc comment in the second revision moved only the head to line
593 and showed the new text. The base still linked to line 592.

We waited 75 seconds in each exploration and in two fresh comparisons per
reader, following the head first in one and the base first in the other.
In the first comparison, daemon memory fell from 161.88 to 25.65 MB with
Chrome and from 158.67 to 24.67 MB with Electron. It stayed below 31 MB
at the end of each idle period. Both readers still showed the declaration
and followed it on the selected side without fetching the answer again.

An earlier comparison of two builds measured the fetched-list path for
[issue #47](https://github.com/JosephWest2/review_master/issues/47).
An inferred receiver with one candidate needed one definition request per
`g`. For each build and reader we measured 36 actions after the cached
jumps and 108 more across three fresh sessions. We reversed the order of
the builds between the last two sessions. The table gives p95 milliseconds
from keydown to list insertion in the DOM and to the second animation
frame after insertion, a proxy for presentation. The fetched-list path
missed its 50 ms budget in both versions. The labels in this table refer
to the two builds from that comparison.

| Inferred receiver | Chrome, DOM / frame | Electron, DOM / frame |
| --- | ---: | ---: |
| Previous, after cached jumps | 31.0 / 48.2 | 19.7 / 48.1 |
| Current, after cached jumps | 107.3 / 113.9 | 166.6 / 179.8 |
| Previous, fresh sessions | 86.6 / 97.3 | 124.7 / 139.9 |
| Current, fresh sessions | 103.6 / 113.9 | 51.8 / 79.7 |
| Previous, simultaneous | 143.9 / 147.2 | 72.8 / 81.1 |
| Current, simultaneous | 148.1 / 159.8 | 82.7 / 97.5 |

The three fresh Electron sessions on the current build took 63.4, 51.8
and 44.5 ms to list insertion at p95. To compare under similar load we
also ran both builds at once, starting 72 pairs of actions per reader.
In those runs the definition requests alone took 142.3 and 144.7 ms at p95
in Chrome and 70.7 and 81.3 ms in Electron, previous and current.
The same lookup on the in-memory index took 0.238 and 0.228 microseconds
at p95 over 2,000 calls per build. All returned the same list.

We measured three fresh Linux release processes per tree. Cold times include
building the manifest. Each process resolved the file 21 times before JSON
encoding. The table gives the median cold time, the median of the three file
medians and the highest of the three p95s. Git and Rust use the 5,000-line
excerpts above. Neither index reached the 1 GiB limit.

| Snapshot | Files | Skipped | Cold, s | File links, ms | Worst p95, ms | Ready JSON bytes | Estimated index bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| rust-analyzer, original | 2,098 | 1 | 0.872 | 0.103 | 0.140 | 150,524 | 161,633,071 |
| rust-analyzer, complete | 2,097 | 0 | 0.892 | 0.106 | 0.177 | 150,525 | 161,633,071 |
| Git | 4,882 | 0 | 1.103 | 4.961 | 5.324 | 1,222,281 | 185,000,191 |
| Rust 1.82 | 49,315 | 20 | 6.435 | 3.328 | 6.102 | 1,403,309 | 1,064,892,447 |

Each 5,000-line Rust caller makes 4,704 calls on 64 types in 98 functions.
One variant calls `emit` throughout. The other calls `emit_0` through
`emit_47` on each type. The original files use explicitly borrowed
parameters and qualified types. The grouped imports bring 16 or 64 types
into scope for calls on owned values. These files have 9,801, 9,786 and
9,768 identifiers respectively.

We alternated builds on one CPU, five fresh release processes per build
and 21 resolutions per process. Both grouped methods by owner. The change
reuses an import check while its scope and receiver order stay the same.
Times are median / p95 milliseconds before JSON encoding. Every variant
kept all 4,704 owners and destination lines and the same bare JSON size.

| Imported types | Names | Before, wall | After, wall | After, thread CPU | JSON bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Original | 1 | 4.23 / 8.17 | 4.35 / 8.21 | 4.35 / 8.18 | 2,229,321 |
| Original | 48 | 5.65 / 13.35 | 5.84 / 13.40 | 5.82 / 11.46 | 2,247,875 |
| 16 | 1 | 28.67 / 55.41 | 4.68 / 6.84 | 4.67 / 6.81 | 2,215,227 |
| 16 | 48 | 31.42 / 47.46 | 6.28 / 8.29 | 6.26 / 8.24 | 2,233,853 |
| 64 | 1 | 94.20 / 177.47 | 5.42 / 10.78 | 5.40 / 10.72 | 2,199,397 |
| 64 | 48 | 94.25 / 111.30 | 7.53 / 10.30 | 7.51 / 10.25 | 2,218,137 |

The matched controls used borrowed parameters with the grouped imports or
owned values with no imports. The highest wall p95 for those six files was
12.23 ms. All twelve files passed the 20 ms budget at p95.

We also fetched the originals and six variants with owned receivers four
times per reader from the running service. All 64 reads fit in one ready
batch each, with the correct owner and source line at every call.

To repeat the 20 ms budget check after `make client`, run

```sh
cargo test --locked -p rvw-intelligence --release --test rust_receivers repeated_typed_calls -- --ignored --nocapture
```

### Navigation accuracy

**What this says about D3.** Keep syntax-based lookup with ranked alternatives.
In 368 hand-checked uses on changed lines across ten languages there were 172
direct jumps, 121 lists, 32 direct external results and 43 without a result.
No direct jump was wrong on this sample. For 265 uses defined in the repository,
244 correct targets came first and 260 were in the first five. For 60 of 103
external uses, the viewer flagged the name as outside or offered best matches.
Of 220 uses in a second diagnostic set, 125 jumped directly. All 125 landed
on the expected declaration. The two sets overlap at 22 positions.

A separate set of 100 small examples had 98 scorable uses. We excluded two
duplicate TypeScript answer keys. Java and PHP each jumped to the wrong type
once when an explicit import and a local type shared a name. After the fix,
there were 71 correct jumps, no wrong jumps, 17 lists, seven external results
and three empty results. Looking up references found 33 of 34 cross-file uses.
The missing reference used a TypeScript import alias.

The [regression cases](#navigation-regression-cases) show where the parser
made wrong choices even when the upstream samples passed. In particular,
a computed property can hide the replacement method, and a call can look
like a C++ declaration. These samples informed the fixes and cannot establish
language-wide accuracy. See [the per-language results](https://github.com/JosephWest2/review_master/pull/51)
and [the accuracy follow-up](https://github.com/JosephWest2/review_master/issues/55).

The Rust index reported 20 skipped source files. Nine contained NUL bytes,
one exceeded the 1 MiB limit and ten hit parser limits. The Laravel sample
had one skipped source file. In a C# partial class where one overload was
in a UTF-16 file, the viewer listed the remaining overload and marked the
index incomplete. See [code intelligence](code-intelligence.md) for the
limits on imports and dispatch.

## Submission and memory

Twenty calls to `submit_review` per repository used distinct commits on one
open stdio MCP session. Timing includes the request, snapshot, comparison,
reading list, durable write and response. It excludes tool discovery.

| Measurement | Target | Git | Rust |
| --- | ---: | ---: | ---: |
| Submit 20 files and 5,000 changed lines | 1,000 ms | 86.92 / 92.91 / 455.54 | 355.24 / 394.87 / 403.23 |
| Idle daemon RSS | Below 50 MB | 28.90 MB | 30.69 MB |
| Peak daemon RSS during indexing and lookup | — | 145.92 MB | 806.22 MB |

Idle figures are Linux resident set sizes after 75 seconds without activity.
They cover the daemon alone. The index can occupy much more memory while active.
The next request after eviction restarted indexing on both trees. Before setting
the GNU/Linux allocator's trim threshold to 1 MiB, a Rust run retained 52.29 MB.
In repeated Rust trials after the change, idle RSS was 29.52 to 31.64 MB.
The threshold change applies only to the daemon on systems using glibc.

## Desktop and browser

**D1, Electron.** Keep the single window with its own pairing. The
same review also opens directly in a browser. Ten isolated Linux launches of
the shell had median cold startup of 245 ms, summed Electron working sets of
487.9 MiB, paired handoff of 111 ms and browser-only navigation of 24 ms. Summed
working sets can count shared pages more than once. In a full application run
the corresponding figures were 299 ms, 360.5 MiB, 113 ms and 46 ms. The shell's
memory cost is substantial. Keeping indexing in the daemon lets a browser use
the same client without starting Electron.

**Markdown journeys (#228).** On Linux, the initial JavaScript stayed at
65,537 bytes before and after this change (gzip level 9). The separately
loaded drawing frame grew from 1,660,546 to 1,661,656 compressed bytes.
In five fresh frames per reader, the median time from frame navigation to
the first drawing request was 232 ms in both Chrome and installed Electron.
Drawing the two-task working day from #228 took 34 ms in Chrome and 29 ms
in Electron at the median. A second journey with a long title, two sections
and two actors took 14 and 15 ms respectively. Drawing times run from the
frame receiving the source to posting the bitmap. They exclude Markdown
paint, queueing and frame startup.

**D2, custom renderer.** Keep the renderer. The first page uses a bounded number
of mounted rows. Tests copied the exact source across 20,000 lines in unified
view and on both split sides, including delayed pages, tabs, mixed line endings
and wrapped Unicode.

Orca in Chrome on Linux announced the side, line number and source in a
20,000-line file. Automatic reading at startup could move focus through the
controls after the code first received focus. When we immediately pressed
`Home` after programmatically focusing the source, it did not reach the
viewer in three of eight trials using native X11 keys.

We repeated the test with `Escape` to focus the code and waited to hear the
line and focus mode before pressing `Home`. Four runs needed one `Escape`,
one took two and one took three. All six kept focus through arrow keys,
`Page Down`, `End` and a return to the first line. We recorded the speech
output without playing audio. VoiceOver remains untested. See
[the focus follow-up](https://github.com/JosephWest2/review_master/issues/39).

Initial JavaScript was 49,775 bytes with
gzip level 9, below the 200 KB target. This counts the startup bundle and
excludes Electron, CSS and the server binary. The release `rvw` executable,
including the embedded web client and grammars, was 38.17 MB on Linux.

**Setup.** Run [the installation steps](../README.md#install-from-source) once.
The application pairs on launch. One `rvw install` registers supported clients
with no configuration questions. The [acceptance test](../desktop/acceptance.mjs)
installs with a temporary prefix, checks registration against four disposable
client configurations and runs the workflow with Git and the installed commands
on the runtime PATH. In a second repository, it checks that pointing at
`math.compute` shows the documentation from `lib.ts` before following
the name to its declaration. This tests the configuration files and the MCP transport.
It does not launch real agent clients. The browser route requires pairing.

**Outside this MVP.** The 500 ms local dictation target needs a speech provider.
The assistant's provider latency needs a connected model. Voice and the built-in
assistant are later work. The agent tool timing above covers the viewer portion
of the assistant target.

## Misses and next steps

The tables report the main comparison between repositories. Separate runs
show how the workload and display conditions affected the results.
All 40 cold index builds and 40 submissions in the latest run met their
respective budgets.

- **Link and file opens.** One Git link took 3.56 seconds. Two prefetched
  files exceeded 50 ms. Six cold code files and six documents exceeded
  150 ms each. Trace review, layout and first-page reads together.
  Measure whether the layout can load earlier while preserving revisions
  during live updates.
- **Search.** Five in-file searches exceeded 50 ms. One snapshot search
  took 720 ms to paint the first result. Separate time waiting for the store
  from scanning and painting. Prioritize visible matches and keep the first
  page independent of the remaining scan.
- **Definition lookup and agent tools.** Earlier runs missed the 50 ms
  presentation target at p95 and the 100 ms tool target. Trace frame
  submission alongside response completion. Measure how long each operation
  waits behind a durable write. Test which snapshot reads can proceed during a
  commit while keeping feedback durable and ordered. See [#47](https://github.com/JosephWest2/review_master/issues/47).
- **Whole-file resolution.** One Git computation took 21.01 ms against a
  20 ms budget. One Rust file took 25.37 ms in a separate 40-file run
  alongside builds. Profile candidate lookup and repeated names in those
  files. Keep resolution off the first paint path.
- **Submission.** In a separate set of 20 submissions on Git, the first took
  1,361 ms and the other 19 were within one second. The p95 was 202 ms.
  Measure initial repository reads, snapshot creation and the durable commit
  separately before changing how the first submission runs.
- **Idle memory.** The earlier Rust miss prompted the allocator change above.
  Repeat the idle and rebuild cycle on macOS before extrapolating the Linux result.
- **Scroll.** The literal 16 ms interval target was missed on both trees. A 60 Hz
  display takes about 16.67 ms per refresh, including on a blank page.
  Five processing times exceeded 16 ms, with a maximum of 25.23 ms. In an
  earlier run, ten movements took more than 16 ms and the longest took
  26.61 ms. Trace layout, page arrival and paint on those frames. Repeat
  the blank-row and interval checks on a higher refresh display.
- **Pointer and comment latency.** Nine moves missed the first traced frame.
  All comments met that target, though four took over one refresh interval
  from dispatch. Separate event queuing from handler work and check the
  first layout of the editor.
- **Desktop handoff.** One macOS CI shell run measured 849 ms through tab
  acknowledgement. That endpoint includes more than the 500 ms link-to-paint
  measurement. Repeat with separate paint and focus timestamps on macOS hardware.

### Opening a folder with no search

On Linux under Xvfb, the installed reader opened the plain directory during
startup with a second document load. We measured from the CLI request to
visible source and, inside the page, from decoding the first row to observing
its text in the DOM. Times below are medians. The first build used four
fresh profiles per mode, the second ten. The accelerated canvas path used
SwiftShader on the same private display.

| Graphics mode | Visible before / after | Decode to source before / after |
| --- | --- | --- |
| Software | 146 / 153.5 ms | 5.6 / 4.9 ms |
| Accelerated canvas | 232 / 147 ms | 84.5 / 6.8 ms |

The first clear of the empty Find canvas took 77.2 ms in the accelerated
case. To isolate that dependency we paused only the test application's
graphics process at the start of the second document, with a 5.68 s safety
release. All four accelerated trials stopped in the clear and missed the
five-second source deadline. Leaving an empty canvas alone let all four
trials reach the source before release, in at most 172 ms. Both software
controls passed on each build. These checks include two accelerated trials
per build with the separate 2D acceleration switch disabled. They reproduce
the observed timeout locally. Earlier hosted logs lacked the milestones
needed to identify the blocking call on those particular runs.

## Navigation regression cases

These tests complement the [upstream samples](#navigation-accuracy).
Each row describes one set of uses after the corresponding fix. A list lets the reader
choose between candidates. We counted a jump as wrong if it opened a different
declaration from the expected one.

| Cases | Uses | Correct jumps | Wrong jumps | Lists |
| --- | ---: | ---: | ---: | ---: |
| Static calls, generic members and shadowing | 32 | 27 | 0 | 5 |
| Variants on those calls and bindings | 39 | 35 | 0 | 4 |
| Constructors, partial types, catch parameters and Python scopes | 16 | 14 | 0 | 2 |
| C# arity and visibility | 3 | 3 | 0 | 0 |
| Namespace, closure and evaluation scopes | 34 | 26 | 0 | 8 |
| Further visibility checks | 50 | 44 | 0 | 6 |
| Qualifiers, switch blocks, functions, classes and imports | 138 | 129 | 0 | 9 |
| C# static imports and base types, CommonJS and named expressions | 24 | 8 | 0 | 16 |
| Variants including reassignment and protected members | 57 | 29 | 0 | 28 |
| Shadowed loaders, loop writes, generator defaults and extension methods | 40 | 21 | 0 | 19 |
| CommonJS method replacements, private class names and C# overloads | 108 | 32 | 0 | 76 |
| Anonymous classes and destructuring writes | 80 | 28 | 0 | 52 |
| Method declarations, receiver scope and extension methods | 100 | 49 | 0 | 51 |
| Constructor parameters, rest bindings and replacement methods | 80 | 33 | 0 | 47 |
| Instance fields, property writes and extension calls | 81 | 32 | 0 | 49 |
| Variants with escaped names and inherited fields | 97 | 36 | 0 | 61 |

The 24-, 57- and 40-use sets originally had 20, 15 and 15 wrong jumps.
All lists in those sets included the intended target. We checked the
bindings with Node and Roslyn. The 138 uses combine three checks. We
corrected three Python line numbers and scored both builds against those
expectations.

The 108 uses and the 80 anonymous class and write cases originally had
63 and 32 wrong jumps. All 128 lists now
include the intended target, though some replacement methods rank eighteenth.
When inheritance could change the selected overload, the resolver can offer
a choice even when the compiler would find only one applicable method.

The next 100 and 80 positions exposed 45 and 46 wrong jumps. All 98 lists
in those checks included the expected target, once in tenth place.

The 81 and 97 positions exposed another 81 wrong jumps. The intended
target appeared in the first three places in all 110 lists after correction.

Some checks include names with no explicit source declaration. The last
column includes implicit parameters for which no jump was appropriate.

| Additional cases | Uses | Correct jumps | Wrong jumps | Lists | No target |
| --- | ---: | ---: | ---: | ---: | ---: |
| Computed JavaScript members and reflective writes | 68 | 0 | 0 | 68 | 0 |
| C# property and event accessors | 10 | 6 | 0 | 0 | 4 |
| Mixed write and accessor cases | 77 | 14 | 0 | 60 | 3 |
| C# lambda parameters and applied JavaScript calls | 37 | 14 | 0 | 22 | 1 |
| Nested captures, selectors and method replacements | 75 | 22 | 0 | 52 | 1 |
| C# patterns and query bindings, spread arguments and bound writes | 18 | 8 | 0 | 10 | 0 |
| Further pattern, query and spread cases | 133 | 53 | 0 | 80 | 0 |
| C# catch and resource lifetimes, JavaScript fallback expressions | 15 | 5 | 0 | 10 | 0 |
| Further binding lifetimes and fallback expressions | 116 | 36 | 0 | 80 | 0 |
| Java and C++ exceptions, C# switch sections | 8 | 8 | 0 | 0 | 0 |
| Conditional arguments and numeric array keys in four JavaScript grammars | 40 | 0 | 0 | 40 | 0 |
| Further handler scopes, switch sections and argument variants | 224 | 80 | 0 | 144 | 0 |
| Java pattern and lambda scopes, C++ loop bindings and controls | 33 | 33 | 0 | 0 | 0 |
| Nested bindings and captures, records and range expressions | 56 | 56 | 0 | 0 | 0 |
| C++ capture initializers, qualified uses and Java scope controls | 37 | 32 | 0 | 5 | 0 |
| Nested C++ captures, references, braces and parentheses | 33 | 33 | 0 | 0 | 0 |
| C++ direct initializers with unrelated declarations and subscripts | 70 | 70 | 0 | 0 | 0 |
| C++ array bounds, macros, attributes and other declarations | 84 | 84 | 0 | 0 | 0 |
| C++ braced declarations and capture controls | 68 | 68 | 0 | 0 | 0 |
| Captures in arguments, expressions and aggregate initializers | 65 | 65 | 0 | 0 | 0 |
| Further direct captures and control cases | 270 | 270 | 0 | 0 | 0 |
| Multiple direct initializers, nested lambdas and array bounds | 106 | 106 | 0 | 0 | 0 |
| C++ reference captures in braced declarations | 44 | 44 | 0 | 0 | 0 |
| Reference captures in nested lambdas, calls and declarations | 198 | 198 | 0 | 0 | 0 |
| C++ declarations with header and translation unit | 60 | 60 | 0 | 0 | 0 |
| Standalone C++ and C headers | 128 | 128 | 0 | 0 | 0 |
| C++ range loops and using directives in headers | 100 | 100 | 0 | 0 | 0 |
| C++ range and condition bindings with C controls | 126 | 126 | 0 | 0 | 0 |
| C++ condition declarations with C controls | 149 | 149 | 0 | 0 | 0 |
| C++ pointer and reference declarations in loop conditions | 288 | 288 | 0 | 0 | 0 |
| C++ parenthesized declarations, comments and assignment controls | 1,190 | 1,190 | 0 | 0 | 0 |
| C++ callable names shadowing a type alias | 160 | 160 | 0 | 0 | 0 |
| C++ member names and imports in conditions | 674 | 662 | 0 | 12 | 0 |
| C++ local types, directives and conditions | 400 | 388 | 0 | 12 | 0 |
| C++ macro lifetimes around conditions | 240 | 204 | 0 | 36 | 0 |
| C++ nested and unnamed namespaces and adjacent comments | 72 | 70 | 0 | 2 | 0 |
| C++ namespace and macro controls | 486 | 486 | 0 | 0 | 0 |
| C++ qualifier lookup and comments within directives | 66 | 66 | 0 | 0 | 0 |
| C++ qualifier and directive controls | 810 | 762 | 0 | 48 | 0 |
| C++ definitions outside their namespace or class | 162 | 162 | 0 | 0 | 0 |
| C++ definition owners, namespace aliases and templates | 720 | 600 | 0 | 120 | 0 |
| C++ function template parameters inside a namespace alias | 36 | 36 | 0 | 0 | 0 |
| C++ template parameters, class members and owners | 756 | 660 | 0 | 96 | 0 |
| C++ class scopes, parameter packs and trailing return types | 144 | 96 | 0 | 48 | 0 |
| C++ callback argument names in a template definition | 36 | 36 | 0 | 0 | 0 |
| C++ callbacks in ordinary functions, templates and local types | 450 | 438 | 0 | 12 | 0 |
| C++ local and returned function types and callbacks in lambdas | 288 | 288 | 0 | 0 | 0 |
| C++ callback exception and return type examples | 12 | 12 | 0 | 0 | 0 |
| C++ prototype and nested callback scope | 338 | 330 | 0 | 8 | 0 |
| C++ typedefs, parameter packs, default arguments and returned pointers | 98 | 98 | 0 | 0 | 0 |
| C++ member callback typedef examples | 27 | 27 | 0 | 0 | 0 |
| C++ local, namespace and member callback declarations | 600 | 564 | 0 | 36 | 0 |
| C++ callback aliases and nested parameter lists | 108 | 108 | 0 | 0 | 0 |
| C++20 local parameters in requirements | 248 | 248 | 0 | 0 | 0 |
| C++20 requirements in the libstdc++ iterator concepts header | 74 | 74 | 0 | 0 | 0 |
| C++ member pointers and sibling callbacks from review | 103 | 103 | 0 | 0 | 0 |
| C++ function and member pointer variants | 50 | 50 | 0 | 0 | 0 |
| C++ callback qualifiers and return types | 294 | 294 | 0 | 0 | 0 |
| C++ callbacks sharing a typedef | 224 | 224 | 0 | 0 | 0 |
| C++ attributes, templates and nested callbacks | 98 | 98 | 0 | 0 | 0 |
| C++ braced initializers and lambdas inside callback declarations | 489 | 489 | 0 | 0 | 0 |
| C++ callback typedefs inside lambdas in other declarations | 446 | 446 | 0 | 0 | 0 |

For the first and third rows, 20 of 68 and 24 of 60 lists omitted the
expected replacement. A computed key can hide which property changed.
Four additional virtual calls opened the lexical declaration in a base
class. The runtime called an override. They are separate from these rows.

The lambda and nested capture sets had 16 and 53 wrong jumps before the fixes. Afterwards
all 74 lists included the expected target in the first three places.
All 364 lists in the next seven sets also contained the target among
the first three results. The Java pattern and C++ loop checks had seven
and 30 wrong jumps before the fixes. The first two C++ capture sets caught
17 wrong jumps and two missing answers. All five lists put the right definition
first. For example, in `[x = x + 1] { return x; }` the initializer reads
the enclosing `x` and the body reads the new capture. With brace and
parenthesis initializers, even an unrelated array bound like `int a[size()]`
could cause a jump to the enclosing parameter. The array and declaration sets
had five and 16 wrong jumps before that correction.

A braced declaration such as `auto f{[x(x + 1)] { return x; }};` exposed
a different problem. The parser could mistake the brackets for a subscript.
In the four sets covering 509 positions the resolver followed 37 names to the wrong declaration
before the fix. We checked all 509 positions in the release resolver and
Chromium.

For reference captures such as `auto f{[&x(y)] { return x; }};`, we
checked each use against the declaration that binds it. Before the fix,
four of the 44 positions in the first reference set and 37 of 198 in the
second opened an outer declaration. We repeated both sets in the resolver
and Chromium. All 54 programs in the second set also compiled and ran
with GCC in C++20 mode.

C and C++ use the same `.h` suffix. The older reader parsed some C++
headers as C and offered an enclosing parameter for uses of a capture.
That gave four wrong jumps in 20 header and source pairs and 36 in a
separate set of 36 C++ and eight C headers. We checked the destinations
in the release resolver and Chromium. The programs compiled and ran in
C++20 or C17 mode.

The first fix still chose the C grammar for some headers containing
range-based loops, including one with `using namespace std;`. A name
inside the loop could open the enclosing parameter. Before the second
fix the 50-header set had 40 wrong jumps and 16 missing answers. Another
set of 48 C++ headers and 12 C controls had 40 wrong jumps. We compiled
the examples, then verified each expected file and line in both the
release resolver and Chromium.

A separate set checks names declared in conditions, including headers
with a macro invocation before the declaration. It uses 55 C++20 and 12
C17 headers. Each program compiled and ran. The previous build made 53
wrong jumps and had no answer at five positions. The release resolver
and Chromium both reached the intended declaration at all 149 positions.
In a traditional loop both parsers can read `Node *node = next` as
arithmetic, leaving a use of the loop variable pointing at an outer
parameter. The loop set checks eight declaration forms with and without
a macro or namespace, each as a `.h`, `.hpp` and `.cpp` file. It checks
the initializer, update, body and return. All 24 programs compiled and
ran as C++20. Before the fix 60 of these 288 jumps were wrong. The
resolver and Chromium agreed at every position after the fix. Another
45 controls in C17 continued to use the enclosing name after assignment.

A second set puts comments and parentheses inside declarators in
`if`, `while`, `switch` and `for` conditions. A reference like
`int & /* current slot */ value = n` and a pointer like
`int (*value) = next` both introduce a new name. The checks cover
1,086 positions in C++20 and 104 controls where C or C++ assigns
through an existing name. The resolver and Chromium agreed. Before
the fix 272 positions opened an unrelated declaration. After the fix
all 1,190 positions reached the expected definition.

When a callable temporarily hides a type alias, the same spelling can
mean an assignment to a call in one condition and a declaration in the
next. In 20 compiled programs, each saved as a source file and a header,
40 of 160 uses opened the wrong declaration in the first implementation
of parenthesized names. After bounding each shadow to its own scope,
all 160 opened the right declaration in both the resolver and Chromium.

A later check covered members and names imported with `using`. These
can hide a type alias even when a method body appears before the
member in the class. Treating an assignment to a call as a declaration
sent 284 of 674 positions to an unrelated name. After the fix, the
release resolver and the viewer agreed. Of 674 positions, 662 reached
the correct declaration directly. The other 12 involved comma-separated
imports that the parser did not fully recognize. All 12 lists showed
the right parameter second. The 390 jumps that already worked kept
their destinations.

A local class can hide a method of the same name. A namespace directive
can also bring a callable into scope. We compiled and ran the examples,
then checked the release resolver and the viewer on 400 positions.
Before the fixes there were 142 wrong jumps. Of these, 130 became
correct jumps and 12 became lists with the right target second.
All 244 previously correct jumps kept their targets. The 14 positions
that originally gave lists now lead directly to the right definitions.

In a separate check a function-like macro could remain active in the
index after `#undef`. This sent 42 of 240 uses to the wrong definition.
After the fix, 30 of those jumped correctly and 12 offered the right
target first. Another 24 previously correct jumps turned into lists with
the right target second. These 36 lists cover conditional directives.
The reader does not evaluate build flags.

The next check exposed 18 wrong jumps in 72 positions. A function in
an unnamed namespace or an enclosing namespace can hide a type name.
A comment next to an `#undef` identifier also kept a macro active past
its end. The reader now checks each enclosing namespace, including
the parents of a compact definition such as `namespace detail::reader`,
and separates the macro name from an adjacent comment. Sixteen wrong
jumps became correct jumps. For the two uses through an indirect import,
the right target came second in the list. The six previous lists became
correct jumps, and the 48 correct jumps retained their targets.

In 27 related programs compiled and run with three control statements,
we checked the same source as a shared header and as a C++ file.
The resolver and the viewer agreed on all 486 positions, including 192
that had led to the wrong binding before this change.

In another 66 positions, an imported namespace could hide an outer one.
A comment between the hash and `undef` could also keep a macro active
in the index. All 22 wrong jumps in this set now reach the right
destination. We compiled and ran 45 more examples in `if`, `for` and
`while` conditions and checked both headers and source files. The resolver
and the viewer agreed on all 810 positions. The 426 existing correct
jumps held. Of the other 384 positions, 336 became correct jumps.
The expected declaration came first in 24 lists and second in 24.

In a definition like `int detail::Reader::run()`, an import in the body
can refer to a name from `detail`. Looking only at the surrounding file
gave 72 wrong jumps in 162 positions. All 162 now reach the correct
declaration. We also compiled and ran 120 programs and checked each
as both a header and a source file. All 240 correct jumps stayed direct.
Of 456 wrong jumps, 336 became correct jumps and 120 became lists. The
right target was first in 60 lists and second in 60. The 24 earlier lists
became correct jumps.

A function template parameter can hide a type or function in the
namespace that owns the definition. The 36 positions in the review
examples included 24 wrong jumps. All 36 now go to the right declaration.
We compiled and ran another 150 programs and tested each as a header and
as a source file. For those 900 positions, 440 wrong jumps became correct
jumps, 316 correct jumps stayed direct and 144 lists stayed lists. The
intended declaration was first in 72 lists and second in the other 72.

A callback parameter's name can also look like a type in the surrounding
function. In the review examples, 24 of 36 lookups previously opened the
wrong binding. All 36 now go to the right declaration. We compiled and ran
another 123 programs and checked the same text in source files and headers.
Of those 738 positions, 348 wrong jumps became correct, 378 correct jumps
stayed direct and 12 lists kept the right target first.

The end of a callback's parameter list can come before its last use of
a name. For example, an argument can determine the callback's return
type. Across 448 positions the previous reader made 228 wrong jumps.
Of those, 224 became correct jumps and four became lists with the
expected declaration first. All 188 correct jumps stayed direct.
These checks used both the release resolver and the running viewer.
They include 17 programs compiled and run with both GCC and Clang.

In a class, a callback type and a field can both name `value`.
The exception specification and return type refer to the callback
parameter. The following method can still read the field. Across
735 uses around callback typedefs, the earlier build made 126 wrong
jumps. The new one made 699 correct jumps and offered 36 lists.
All 36 included the expected definition.

Local parameters of a C++20 `requires` expression last through its
requirements. Of 248 uses in compiled examples, 140 previously went
to an enclosing name. All 248 now open the correct declaration.
We also opened the unmodified `bits/iterator_concepts.h` from
libstdc++ 16.2.1 as a one-file snapshot. All 74 uses of its 31 local
parameters in 22 such expressions jumped to their declarations.
The previous reader gave no destination for those uses. The resolver
checks included the declaration column, and Chromium checked the
destination in the viewer. The header was part of the snapshot.

In a later check a qualified member pointer and two callbacks
declared together led to wrong jumps. The previous build made 211
wrong jumps across 769 uses. The updated resolver and viewer found
the intended declaration at all 769 positions. We checked declaration
columns as well as lines, since a callback can reuse a parameter name
on the same line. Recovery can omit a reference to the owner of a
member pointer.

A braced initializer or a lambda inside a callback's return type
could also end the declaration early. Of 489 positions, 201 previously
opened a wrong declaration, 25 produced lists that lacked the target
and 58 had no result. All 489 opened the expected declaration after the
fix, including uses of two aliases declared together.

Keeping braces together exposed a second problem. A lambda in a typedef
can declare its own callback. The parser skipped that inner declaration
and sometimes opened a global variable with the same name as a parameter.
In 446 checks, the earlier build had 98 wrong jumps and 176 missing results.
Tracking the inner and outer declarations separately gave 446 correct jumps.
I also checked peek, follow, Back and references with no comparison and on
each side of unified and split comparisons. All 20 cases passed, up from ten.

These sets overlap and are regression checks.
