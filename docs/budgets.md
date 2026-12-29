# Performance budgets

These are the targets for a desktop machine and snapshots of up to 50,000 files. `AGENTS.md`
("The design") says what they mean for a change. CI runs the behavioural tests with no
wall-clock threshold, because timing depends on the machine. The numbers come from runs on one
machine and are recorded here.

Method: Linux release builds on an Intel Core i5-13600KF with Chrome at 1440×900, on two trees,
Git (about 5,000 files) and Rust (about 50,000 files). Times are median / p95 / max in
milliseconds unless a row says otherwise.

## Measured

| Budget | Target | Git | Rust | Misses, Git / Rust | Measured |
| --- | --- | --- | --- | --- | --- |
| Open a link from a chat window, client not loaded | 500 ms to paint | 197.05 / 423.20 / 3556.80 | 217.85 / 343.60 / 349.20 | 1 / 0 | 2026-12-13, a77cdb08 |
| Open a prefetched file from the reading list | 50 ms to paint | 19.30 / 44.80 / 51.20 | 19.50 / 39.60 / 76.20 | 1 / 1 | 2026-12-13, a77cdb08 |
| Show the note of a reading list entry | With the selection, no request | prometheus · 15.80 / 32.00 / 32.30 | — | 0 / — | 2026-12-22, #698 |
| Open a cold 5,000-line file | 150 ms to paint | 73.05 / 148.70 / 170.10 | 114.25 / 183.50 / 203.60 | 1 / 5 | 2026-12-13, a77cdb08 |
| Open rendered Markdown, 2,000 lines | 150 ms to paint | 71.00 / 130.50 / 163.70 | 112.80 / 192.00 / 210.30 | 1 / 5 | 2026-12-13, a77cdb08 |
| Mark matches in a 20,000-line file | 50 ms from the keystroke | 24.66 / 43.92 / 53.31 | 29.06 / 72.91 / 227.88 | 1 / 4 | 2026-12-13, a77cdb08 |
| First snapshot search result | 200 ms | 60.90 / 82.20 / 93.00 | 93.75 / 135.30 / 720.30 | 0 / 1 | 2026-12-13, a77cdb08 |
| Scroll a 20,000-line file | No frame with more than 16 ms of main-thread work | 2.90 / 9.57 / 25.23 main-thread work | 3.16 / 9.68 / 18.94 main-thread work | Missed: 2 / 3 of 720 frames | 2026-12-13, a77cdb08 |
| Mark the code under the pointer | Next frame, no request | 1.45 / 5.29 / 19.42 | 1.30 / 1.47 / 1.73 | 9 / 0 of 120 | 2026-12-13, a77cdb08 |
| Open a comment blurb at the pointer | Next frame | 11.64 / 17.64 / 28.64 | 8.39 / 15.27 / 15.77 | 0 / 0 | 2026-12-13, a77cdb08 |
| Show an agent's location list | 100 ms from the tool call to the list on screen | 18.20 / 33.39 / 47.21 | 13.88 / 21.25 / 47.47 | 0 / 0 | 2026-12-13, a77cdb08 |
| Build the index cold, seconds | 10 s (5,000 files) or 90 s (50,000 files), UI not blocked | 1.06 median | 5.54 median | not recorded | 2026-12-15, 51cb8579 |
| Resolve every identifier in a 5,000-line file, with its lists | 20 ms, off the first-paint path; about 29 on the slower machine used here | SymPy `test_polytools.py` · 19.0 median | — | [below](#links-of-a-file) | 2026-12-26, b1491ea7 |
| Ready parser definition jump, key to DOM | Next frame, no request | 1.50 / 5.20 / 13.00 | 1.30 / 4.50 / 7.10 | 0 / 0 | 2026-12-13, a77cdb08 |
| Ready indexed definition jump, key to DOM | One request, 50 ms at p95 | TypeScript fixture · 27.55 / 57.20 / 102.40 | — | p95 missed in 3 of 3 runs | 2026-12-22, 0496c616 |
| Fetched definition list, key to presentation | 50 ms at p95 | 36.70 / 41.20 / 67.20 | 36.50 / 49.10 / 108.90 | p95 met on both | 2026-12-13, a77cdb08 |
| Submit 20 files and 5,000 changed lines | 1 s | 86.92 / 92.91 / 455.54 | 355.24 / 394.87 / 403.23 | 0 / 0 | 2026-12-13, a77cdb08 |
| Idle daemon memory | Under 50 MB | 28.90 MB | 30.69 MB | 0 / 0 | 2026-12-13, a77cdb08 |

- The note was timed from the click to its paint on a review of two prometheus commits (665 to
  3,315-line Go files), with software drawing and other jobs running: next, back and cold entries.
  With two more busy processes it took 15.70 / 104.20 / 164.80 over 20 entries.
- The interface font (158 KB) is read before the first text is drawn (2026-12-28, a 4-core machine 1.5
  times slower than that of the budget, headless Chrome, a small review, 60 loads each in turn, median /
  p95 in ms): the code is on screen after 153 / 178, before 143 / 174 with a system font.
- `j` without a reading list, in a review of 25 changed files among 50,000 (2026-12-28, e342d058, a
  4-core Xeon at 2.10 GHz, headless Chrome at 1280×720, from the key to the frame with the rows):
  41 / 44 / 53 over 24 steps, before 214 / 227 / 259. It keeps the budget of a prefetched file.
- With very many changed files the first `j` waits for one request (3dee7dc6, same machine, two
  runs right after opening a review, one in a working tree, in ms): 30,000 files 25 and 162, and 187.
  50,000 files 32 and 115, and 286. Before #1069 it was 97 to 201 and 181, and 140 to 305 and 297.
  A working tree misses the 150 ms of a cold file, because the daemon compares all files first.
- Marks on 5,000 changed files among 50,000 (2026-12-29, #1125, a 4-core machine 1.5 times slower than
  that of the budget, headless Chrome at 1280×720, in ms). `x`, from the key to the frame with the
  count: 15 / 26 / 26. `j`: 50 / 65 / 65, and 51 / 60 / 60 with 4,000 marked files hidden. A `j` that
  has to pass over all 4,000 takes 234, if it was not read ahead. The marks come 0.2 to 0.8 s after the
  code, in a request of 158 / 203 / 203 beside the 149 / 189 / 189 of the explorer's.
- Indexed jumps used a three-source-file TypeScript fixture on the same i5-13600KF, Linux release build and headless Chrome at 1440×900, capped at three CPU cores and 5 GB of memory with no swap. Each run measured 30 warm jumps after five warmups.
- With TypeScript and Python indexes attached (2026-12-22, 021ee684), the daemon resolved
  and encoded all links in a 5,000-line TypeScript file in 4.15 / 8.85 / 12.93 ms over 60
  warm requests. MCP `list_indexers` took 12.82 / 36.05 / 44.42 ms over 30 calls.
  Idle RSS after 75 seconds was 32.06 MB.
- With 12 indexes attached, eight of them for projects below the root (2026-12-23), resolving
  5,000 indexed links took 6.06 / 7.00 / 7.96 ms, against 5.75 / 5.99 / 7.00 with one index
  before. Opening apache/superset (12,821 files) with nine attached took 156 / 187 / 202 ms,
  against 158 / 195 / 213 with none before.
- The two-index fixture had three TypeScript files and one Python file. Under the same
  limits, with another heavy job running, each ready jump made one request. The three
  runs measured 35.10 / 82.20 / 84.40, 21.60 / 75.50 / 84.60 and 24.20 / 51.50 / 107.00 ms
  in headless Chrome, with 30 jumps after five warmups per run.
- Kubernetes v1.34.0 (`f28b4c9e`, 2026-12-22, Review Master `46c0d8d3`) used the same
  Linux release and headless Chrome setup, capped at three cores and 9 GB with no swap.
  `rvw index build` with scip-go 0.2.10 attached the 241.61 MiB export in 289.25 s
  including 6.21 s from SQLite creation through verification and publication (10 ms
  sampling). The 255.98 MiB database held 4,747 documents and 2,480,544 occurrences.
  One generated Go file exceeded the 2 MiB reader limit. Daemon RSS peaked at 496.61 MB
  during import and 782.20 MB during navigation, then fell to 39.25 MB after 75 s idle.
- On `ExpectNoError` (6,108 sites), three runs of 30 ready indexed jumps each after five
  warmups took 38.90 / 71.60 / 84.20, 41.00 / 109.00 / 109.60 and 41.20 / 84.80 / 87.80 ms.
  All three missed the 50 ms p95 target. Where used, key to first results in the DOM,
  took 25.50 / 47.80 / 50.20, 23.40 / 56.20 / 67.40 and 32.20 / 71.50 / 72.70 ms.
- The index row is a median only: five fresh runs per tree, with no p95, maximum or misses recorded.
- `index.rebuild_seconds` at 30, the default, with an edit every two minutes (2026-12-28, 4-core cloud
  Linux). It leaves 0.5% without the setting.

  | Project | The index answers | A build takes | Processor time | Peak memory |
  | --- | --- | --- | --- | --- |
  | rust-analyzer `7a714337`, 2,403 files | 36 to 37% | 46 s | 318 s in ten minutes | 3.7 GB |
  | cobra `7e34714` (Go), 17,000 lines | 74% | 1 to 2 s | 19 s in eight minutes | 0.2 GB |

- With a SCIP index built by `rvw index build` on rust-analyzer `adef9486`, resolving and
  encoding all 6,555 links in `config.rs` (4,389 lines) took 12.31 / 12.55 / 12.59 ms
  after switching files and 9.13 / 9.35 / 10.26 ms on repeat. All 61 requests in each
  case finished within 20 ms (Linux release, three cores, 2026-12-22, `820f027a`).
- With a Java index, all 17,655 links in Commons Lang 3.17.0 `ArrayUtilsTest.java` (6,580 lines)
  took 30.0 / 31.8 ms (median / p95 of 60) after switching files and 22.7 / 24.7 on repeat, 23 and
  17 per 5,000 lines (2026-12-29, 2e411170, a 4-core machine where the 20 ms are 29).
- With a C# index, median / p95 of 60 after switching files (2026-12-29, the same machine). Jellyfin
  `EncodingHelper.cs` (7,509 lines, 11,413 links) took 31.8 / 34.6 ms, 21 per 5,000 lines.
  Newtonsoft.Json `JsonSerializerTest.cs` (8,217 lines, 13,199 links) took 49.2 / 54.3 ms, 30 per 5,000,
  **1 over there**. The parser alone takes 44 of them. On repeat it is 40.4 / 44.7 ms, 25 per 5,000.
- Links of a Go file whose 5,000 calls all have their definition in another module (2026-12-28, a
  4-core machine 1.5 times slower than that of the budget, two files in turn). 20 ms there are 29 here.
  With two, four and eight indexes it is 26 to 28 ms of work, 18 on the budget machine. With one, when
  the parser finds the other module, it is 31 to 33, **1 to 2 over there**. The first reading is 41 to
  49, **7 to 13 over there**, once for each file. Over HTTP it is 51, 46, 46 and 48 ms, against 33, 37,
  43 and 41 when the names were called external. Two large files of opentelemetry-go with 25
  indexes took 32 ms, as before.
- A file without a grammar (2026-12-26, a 4-core Xeon at 2.10 GHz, slower than the machine above,
  headless Chromium, 10 cold files each, median / max in ms). The rows keep the budget for a cold
  file, and the colours have none.

  | File | Text, before | Text | Colours |
  | --- | --- | --- | --- |
  | Ruby, 1,700 lines | 40 / 45 | 42 / 46 | 120 / 134 |
  | Ruby, 5,000 lines | 39 / 43 | 42 / 44 | 251 / 268 |
  | Kotlin, 1,700 lines | 39 / 40 | 40 / 52 | 85 / 101 |
  | Kotlin, 5,000 lines | 40 / 43 | 39 / 54 | 185 / 203 |
  | SCSS, 1,700 lines | 40 / 44 | 44 / 53 | 319 / 356 |
  | Scala, 5,000 lines | 42 / 48 | 45 / 54 | 1,290 / 1,334 |

  The limit is 10 seconds of processor time. On that machine Scala 2.13.15's `Contexts.scala`
  (101 KB) needs the most, 4.3 s. `Types.scala` (241 KB) needs 2.0 s, also with twelve busy
  processes beside it, where it takes 7 s by the clock.

  A page asks for colours in short requests, because a browser opens six connections to the
  daemon and the text of a file may need one. The table is older than that and was measured with
  other files. In one comparison with a generated 5,000-line Ruby file, the short requests moved
  its colours from about 300 to 400 ms, so expect about 0.1 s more than the table for a file that
  takes longer than 0.1 s. With twenty files open that use up their time, on the same
  4 cores (2026-12-26), four helpers run at most and all files have their colours after 101 s. The
  text of a cold 1,500-line Rust file takes 99 to 117 ms beside them, and 65 to 81 ms alone.
- Large text files have no budget of their own. The limits of the view (16 MB, 500,000 lines, 2 MB for
  a line) come from these numbers (2026-12-28, #1089, a 4-core machine 1.5 times slower than that of the
  budget, headless Chrome). Each file has one changed line, unless the table says otherwise.

  | File | Open | A jump to rows not read yet | Daemon, highest |
  | --- | --- | --- | --- |
  | 3 MB, 200,000 lines | 36 to 135 ms | 56 ms | 128 MB |
  | 6 MB, 400,000 lines | 212 ms | 54 ms | 164 MB |
  | 14 MB, 480,000 lines | 78 to 278 ms | 30 to 67 ms | 115 MB |
  | The same, all lines in another order | 3.3 s | 58 to 67 ms | 188 MB |
  | One line of 1.5 / 2 / 5 MB | 1.2 to 1.6 / 1.9 / 4.4 s | | |

  The comparison alone took 0.1 to 0.2 s with a line added to each of 100,000 records or every
  second of 480,000 equal lines changed, and 1.2 to 3.1 s with 500,000 lines in another order.
  The daemon is back at 32 MB after 80 s idle. It keeps one such file beside smaller ones. Two that are
  read in turn, as in two windows, are compared again for each page. So is the file for each comment
  on it when a revision comes: 10 comments took 3.5 s in 3 MB of YAML and 3.1 s in 8 MB of JSON.

  Untracked files keep their limit of 1 MB, because the page looks every 2.5 s and each look at a
  changed file keeps a copy: a growing log of 3.6 MB wrote 38 MB in 30 s.
- Finding moved files (2026-12-29, #1116, a 4-core machine 1.5 times slower than that of the budget,
  release build, median of nine). A comparison is built for each file that is opened, so the daemon
  keeps the last 16 answers. The limits are a million pairs and 64 MB of files.

  | Comparison | Files shown, before | Now | The first time | Again (before) |
  | --- | --- | --- | --- | --- |
  | 40 moved files | 80 | 40 | 5 ms | 0.0 ms (0.0) |
  | vite 5.4.0 to 6.0.0 | 665 | 655 | 14 ms | 0.9 ms (0.6) |
  | webpack 4.47.0 to 5.99.9 | 6,765 | 6,726 | 125 ms | 4.6 ms (4.1) |
  | 10,000 moved files, 58 MB | 20,000 | 10,000 | 0.72 s | 14 ms (11) |
  | 1,000 files with one name, 31 MB | 2,000 | 1,000 | 0.33 s | 1.0 ms (0.8) |

  The first time takes up to 18, 23 and 44 MB more at its peak for the last three.
- Scroll: the budget counts main-thread work, the part the harness can attribute to the
  application. No row was blank in 720 samples per tree.
- Very large repositories (2026-12-28, 2452e1ab, a 4-core machine slower than the one above, median
  of three to five, before #1088 in brackets). Linux has 87,913 files here and Kibana 54,928. A common
  word has its first result after 70 to 90 ms, as before. A rare name misses the budget, because all
  files before it have to be read.

  | | Linux | Kibana |
  | --- | --- | --- |
  | *Find a file*: `fork.c` first in the list, typed in 0.8 s | 0.36 s (4.4) | — |
  | Search all files, to the end | 3.6 s (11.0) | 1.5 s (4.4) |
  | First result of a rare name | 2.0 s (5.9) | 0.6 s (1.8) |
  | Daemon after a search | 27 MB (24) | 28 MB (24) |
  | Page after *Find a file* | 57 MB (45) | — |
- Both panes open (2026-12-28, #133, a 4-core machine 1.5 times slower than that of the budget, headless
  Chrome at 1920×900, generated TypeScript). They keep the budgets for opening and scrolling. Median /
  p95 / max in ms: 21 repeated `v` from the key to the frame after its rows are there, which is one or two frames later than
  the paint, and the main-thread work of 237 frames of 120 pixels each. Peek is what the second pane
  replaced, measured in the same way.

  | File | Open, Peek | Open | Scroll Peek | Scroll the second pane | Scroll the main one, alone | With both open |
  | --- | --- | --- | --- | --- | --- | --- |
  | 5,000 lines | 60.8 / 65.5 / 65.5 | 43.7 / 45.5 / 71.7 | 8.0 / 8.7 / 9.2 | 1.8 / 2.9 / 3.6 | 1.3 / 1.5 / 1.8 | 2.1 / 2.3 / 2.9 |
  | 30,000 lines | 56.0 / 60.9 / 63.4 | 48.5 / 78.3 / 84.3 | 7.9 / 9.1 / 10.5 | 1.6 / 1.8 / 2.3 | 1.5 / 2.3 / 2.7 | 2.4 / 3.5 / 4.5 |

  The first open took 79 and 85 ms, before 59 and 52. No frame was blank.
- The location list is the viewer's share of the assistant's budget, run over MCP `show` with no
  model. The provider's time before the tool call is outside the budget.
- Idle memory is the daemon alone after 75 s without activity, during which the in-memory index
  and the files read last are released; the next request reads them again.
- Idle memory after more use, on another machine (4-core cloud Linux, glibc 2.39, 2026-12-25,
  `2e88b36b`), median / max of five runs in MB, before that commit and with it: a review of three
  files 24.7 / 24.9 and 24.8 / 25.2, 2,000 indexed Rust files 117.1 / 119.2 and 27.5 / 28.0,
  8,000 files 102.7 / 200.9 and 27.7 / 28.7, 60 TypeScript files of 400 lines read heavily
  45.7 / 46.6 and 34.9 / 36.5. The first page after the rest took 12 to 40 ms, before 5 to 6.
- With a precise index of rust-analyzer and its window left open after ten edits, the daemon was at
  38.6 MB after 100 s of rest, and at 46.7 before it also gave back what the open window's checks free
  (2026-12-28, one run each, same kind of machine). The program itself is 25 MB of that.
- After 20 submissions of 5,000 lines in a repository of 50,000 files, one after another and with
  nobody reading, the daemon idles at 21 MB (2026-12-26, #116, same kind of machine).

## Index size

One side of a comparison is indexed up to an estimated 2.5 GiB, which is enough for the whole of
Kubernetes. Files go in by the order of their paths, stylesheets last
([their part](parser-support/css.md#custom-properties)), and those after the cap have no navigation
([what a reader sees](parser-support/every-language.md#large-and-unreadable-files)). Indexing a
project's own source before its tests was considered and not chosen (#559).

| One side | Files indexed | Peak memory | Build |
| --- | --- | --- | --- |
| Kubernetes 1.34.0 | 16,133 | 1,376 MB | 18.2 s |
| Go 1.24.0 | 10,508 | 848 MB | 10.4 s |
| TypeScript 5.7.2 | 37,598 | 990 MB | 34.5 s |
| CPython 3.13.1 | 3,016 | 487 MB | 7.6 s |
| Django 5.1.4 | 2,944 | 174 MB | 2.1 s |

A file that is the same in several sides or comparisons is held once. The daemon keeps the indexes
of two comparisons for a minute after the last request. While it builds one, it drops the other,
large or small, if no window shows it and all indexes together are estimated above 5 GiB (twice the
cap of a side). Going back builds it again. A build ends about 3 seconds after no window
shows its comparison or waits for it.

| The whole daemon | Peak memory, before | Peak memory | Going back to the first |
| --- | --- | --- | --- |
| Kubernetes 1.33.0 to 1.34.0 | 1,913 MB | 1,909 MB | — |
| Linux 6.6 to 6.12, both sides over the cap | 3,207 MB | 3,206 MB | — |
| Kubernetes, then Linux in the same window | 5,012 MB | 3,876 MB | 32.6 s, before 0.1 s |
| Linux, then Kubernetes in the same window | 5,046 MB | 3,915 MB | — |
| Kubernetes and Linux, each in a window | 5,015 MB | 4,987 MB | At once |
| Two reviews of Kubernetes, one line each | 1,779 MB | 1,775 MB | 0.1 s |
| Two reviews of Elasticsearch, one line each | 1,830 MB | 1,829 MB | 0.1 s |
| Linux 6.6 to 6.12, then a review of 6.12 | — | 3,649 MB | At once |
| Kubernetes 1.33.0 to 1.34.0, then a review of Elasticsearch | 3,681 MB | 3,406 MB | 0.1 s |
| A review of Linux 6.12, then one of Kubernetes | 4,053 MB | 3,788 MB | 0.1 s |

Two very large comparisons that are both on screen still take 5 GB. With 4 GB of memory left for the
daemon, the system then ends it, and the window closes. After 76 s without a request it is back at
36 MB. A window closed 4 s into the build of Linux costs 9 s of processor time after that, before
105 s. Measured on the machine below in one or two runs each, 2026-12-26. Before: 78d56ab0, the two
reviews of one repository af8bc0ed, the last two rows 7652a519. Now: 627706c9, Linux alone e7b1e148,
and at 117266ce the last two rows and Kubernetes and Linux in the same window.

The machine is a 4-core cloud Linux with 15 GB. The table of one side was measured on it on
2026-12-26 at 4e862eea, as the median of three runs.

## Links of a file

What the app does for a file: resolve every name and rank the list of candidates of each. The time
is the median of warm passes of the `navigation` example in `crates/server`, in ms. Over HTTP the
encoding comes on top. A page ends after 40 ms of work, so the first one takes 45 to 65 ms for a large
file, depending on the machine and on how much it holds.

| File | Lines | All links | All pages over HTTP |
| --- | --- | --- | --- |
| SymPy 1.13.3 `test_polytools.py` | 3,771 | 19 | 36 |
| SymPy `test_solveset.py` | 3,548 | 20 | 32 |
| SymPy `test_solvers.py` | 2,703 | 11 | 22 |
| Kubernetes 1.34.0 `kubelet_test.go` | 4,594 | 28 | 38 |
| Kubernetes `core/validation/validation_test.go` | 29,433 | 114 | 184 |
| Lucene.NET 4.8.0-beta17 `CheckIndex.cs` | 2,540 | 10 | 22 |
| Lucene.NET `TestSort.cs` | 2,017 | 8 | 16 |
| rust-analyzer 2025-12-15 `nodes.rs` | 10,083 | 32 | 71 |
| TypeScript 5.7.2 `compiler/utilities.ts` | 12,098 | 102 | 120 |

The machine is the one above, about 1.5 times slower than that of the budget, so 20 ms there are
about 29 here (2026-12-26; C# and HTTP at 4e8a2484, the rest at b1491ea7). **The budget is not
reached everywhere.** In C# projects as large as the class libraries of Mono 6.12, 248 of 297 files
with 2,500 lines or more take longer than that, or than that per 5,000 lines, `ListView.cs` 128 ms.
In Kubernetes it is 1 to 17 of 262 files with 2,000 lines or more here, depending on how busy the
machine is, and 86 on another machine. In the `src` of TypeScript it is 2 to 6 of 40. SymPy, Django,
rust-analyzer and Lucene.NET have none.

Most of what is left is going once through all declarations of names as common as `Name` or `x`, up to
5 ms for one name. Avoiding that needs lists ranked ahead in the index, which costs memory and time
to build.

## Other budgets

| Budget | Target | Latest | Measured |
| --- | --- | --- | --- |
| Client JavaScript at startup, compressed | Under 200 KB | 155,562 bytes at gzip level 9 | 2026-12-29, 26c6dfbf |
| Setup from install to first review | One command, `rvw install`, no configuration | Passes in every `make acceptance` run | — |

The JavaScript figure counts the startup bundle. It leaves out Electron, CSS, separately loaded
frames and the server binary.

## A working tree that changes

These have no budget yet. A reader opens a hover card, *Where used* and a definition over and over for
ten minutes. Meanwhile a script saves three files every 4 s, now and then changes 1,000 or 3,000, and
commits (2026-12-27, a 4-core Xeon, headless Chromium, both builds side by side, so the times are high;
median / p95 / max).

| | Go, 14,000 files, before | Now, 8e8f29c2 | Rust, 50,000 files, before | Now |
| --- | --- | --- | --- | --- |
| *Where used* answered, of those opened | 8 of 23 | 53 of 53 | 7 of 25 | 56 of 56 |
| *Where used*, s | 2.0 / 5.0 / 5.0 | 1.9 / 5.0 / 12.5 | 2.0 / 3.5 / 3.5 | 3.5 / 5.0 / 5.0 |
| Jumps, of the presses of `g` | 3 of 22 | 47 of 53 | 9 of 25 | 56 of 56 |
| Hover card, ms | 21 / 32 / 35 | 17 / 26 / 33 | 20 / 40 / 43 | 17 / 37 / 68 |
| Check that finds a change, ms | 607 / 826 / 1,119 | 548 / 716 / 1,000 | 1,290 / 1,578 / 1,743 | 1,254 / 1,525 / 6,954 |
| Index of a new version, s | 4.5 / 6.0 / 13.2 | 1.9 / 5.1 / 12.0 | 3.4 / 4.6 / 6.6 | 2.5 / 3.7 / 4.8 |
| Processor, of one core | 95 % | 44 % | 111 % | 79 % |
| Memory at its peak, MB | 1,389 | 1,290 | 1,182 | 1,189 |

*Where used* on a version that has just come waits for its index. In Go `g` opens a choice instead of
jumping while 3,000 untracked files leave the index incomplete: the 6 others, and some before.

## Very large repositories

Targets for up to 400,000 files on the machine of the budgets, and one run each on a 4-core cloud Linux
that is 1.5 times slower (2026-12-29, #1127, release build, headless Chrome at 1280×800, files in the
disk cache). In brackets `main` at 3e2a78a2 with its limit of 100,000 raised. The one with 400,001 files is
generated, with 20,041 folders. The one with 49,981 is a part of it.

| | Target | 49,981 files | Linux 6.18, 91,166 | Kibana, 143,314 | 400,001 files |
| --- | --- | --- | --- | --- | --- |
| Sent to the page with the explorer | 2 MB | 0.9 MB (22) | 0.9 MB (35) | 0.9 MB (72) | 0.9 MB (166) |
| *Find a file*, first match | 500 ms | 0.09 s (0.16) | 0.14 s (0.26) | 0.37 s (0.65) | 0.46 s (0.79) |
| Submit 300 changed files | 1 s | 0.16 s (0.8) | 0.25 s (1.5) | 1.0 s (5.3) | 0.9 s (5.5) |
| `j`, median of ten | 150 ms | 58 ms (70) | 56 ms (93) | 86 ms (424) | 94 ms (745) |
| Daemon before the parser has its index | 500 MB | 65 MB (322) | 86 MB (508) | 157 MB (1,791) | 335 MB (3,044) |
| Daemon 80 s after the window closed | 50 MB | — | 42 MB (46) | 41 MB (42) | 42 MB (42) |

- The parser index then takes up to 2.8 GB, as before. It has a limit of its own.
- An edit of one file saves 0.05 to 0.2 MB, before 54 MB with 400,000 files.
- A look at the working tree takes 0.3 s for Linux, 0.75 for Kibana and 1.15 for 400,000 files, where
  `git status` alone takes 0.8.
- A filter that matches 179,578 of 400,001 files is complete after 2.8 s. *Contains* takes as long as a
  search, 5.4 s there.

The first source does not wait for the list of files. Medians of three runs, from the start of `rvw`
with a daemon running, on a faster 4-core cloud Linux (2026-12-29, ab27a3e2 and later). In brackets
`main` at 3b34fcde on the same machine:

| | Target | 2,001 files | 50,001 | Linux 7.4, 98,444 | Kibana, 143,316 | 400,001 |
| --- | --- | --- | --- | --- | --- | --- |
| First source | 1 s | 0.32 s (0.32) | 0.53 s (0.52) | 0.38 s (0.84) | 0.47 s (1.43) | 0.55 s (2.20) |
| Explorer | 3 s | 0.32 s (0.32) | 0.53 s (0.52) | 0.98 s (0.77) | 1.58 s (1.33) | 2.16 s (2.20) |
| `rvw <folder>` returns | 3 s | 0.08 s (0.08) | 0.27 s (0.28) | 0.75 s (0.58) | 1.47 s (1.17) | 2.38 s (1.96) |

Edits of a file that is not open, 14 at random moments with the window in front, and what a window
that watches takes of a processor core:

| | Target | Kibana | 400,001 files |
| --- | --- | --- | --- |
| Until the page has the edit, median | 8 s | 2.8 s (2.9) | 6.6 s (7.1) |
| The slowest | 8 s | 7.0 s (4.3) | **9.8 s** (10.3) |
| Back at the window half a second after an edit, median | 2 s | — | 1.5 s (7.2) |
| Processor while a window watches | 40 % of a core | 25 % (25) | 35 % (34) |

- With 400,001 files the slowest edit and the processor cannot both keep their target. A look takes
  2.5 s of processor time, 0.9 of it for Git. With a rest of three times its length instead of four the
  slowest edit took 7.9 s and the window 43 to 52 % of a core.
- `rvw` returns up to 0.4 s later than before, because the page loads beside the listing.

## Not yet measured

- **Dictation:** first partial text within 500 ms of starting to speak, with a local provider.
  Voice is not built.
- **Other browsers:** the viewer budgets apply in Electron and in a paired browser (Chromium,
  Firefox, WebKitGTK, Safari on macOS). Only Chrome and Electron have been timed.
- **macOS:** nothing here has been timed on macOS hardware. macOS CI runs the workflows untimed.

## Navigation accuracy bar (proposed)

The bar a language must meet to be called first class. No language has been measured against
it yet; the sample so far is pooled across ten languages.

- Wrong jumps stay under 1% of jumps made. The share of identifiers that jump at all is
  reported, with no bar.
- For names defined in the repository, the right definition is jumped to or listed first in at
  least 85% of cases, and jumped to or in the first five in at least 95%.
- Names defined outside are reported as outside, or shown as clearly marked best matches, in at
  least 90%. The warm lookup time is the fetched-list row above.
- The error rate is counted over jumps, not all identifiers, so refusing to jump cannot pass.
  No wrong jump in 200 shows only under 1.5%; showing under 1% takes at least 300 jumps per
  language with none wrong. The first 200 per language find the kinds of failure.
- A person settles an answer in doubt. References, and go to implementation where it exists,
  are measured separately with no threshold yet.

Latest pooled sample (2026-12-13, a77cdb08): 368 hand-checked uses on changed lines in ten
languages gave 172 direct jumps with 0 wrong. Of 265 names defined in the repository, 244 (92%)
were first and 260 (98%) were in the first five. Of 103 external names, 60 (58%, under the 90%
bar) were flagged.
