# Performance budgets

These are the targets for a desktop machine and snapshots of up to 50,000 files. CI runs the behavioural
tests with no wall-clock threshold, because timing depends on the machine. Each row has the latest
number.

Linux release builds on an Intel Core i5-13600KF with Chrome at 1440×900, on two trees: Git (about 5,000
files) and Rust (about 50,000). Times are median / p95 / max in milliseconds unless a row says otherwise.
Numbers marked ¹ are from a 4-core cloud Linux that is about 1.5 times slower, so 20 ms are about 29
there.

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
| Resolve every identifier in a 5,000-line file, with its lists | 20 ms, off the first-paint path | SymPy `test_polytools.py` · 19.0 median | — | not met everywhere, see below | 2026-12-26, b1491ea7 |
| Ready parser definition jump, key to DOM | Next frame, no request | 1.50 / 5.20 / 13.00 | 1.30 / 4.50 / 7.10 | 0 / 0 | 2026-12-13, a77cdb08 |
| Ready indexed definition jump, key to DOM | One request, 50 ms at p95 | TypeScript fixture · 27.55 / 57.20 / 102.40 | — | p95 missed in 3 of 3 runs | 2026-12-22, 0496c616 |
| Fetched definition list, key to presentation | 50 ms at p95 | 36.70 / 41.20 / 67.20 | 36.50 / 49.10 / 108.90 | p95 met on both | 2026-12-13, a77cdb08 |
| Find a name, key to rows, all files¹ | As *Find a file*, at most 100 ms | Django · 39 / 58 / 61 | 103 / 142 / 204 | 0 / missed | 2026-12-31, 0caafdbf |
| The same for *Find a file*¹ | — | Django · 26 / 40 / 49 | 64 / 123 / 163 | — | 2026-12-31, 0caafdbf |
| List the names of the open file¹ | 150 ms | Django, 170 names · 78 / 109 / 109 | 250 names · 91 / 112 / 112 | 0 / 0 | 2026-12-31, 0caafdbf |
| Submit 20 files and 5,000 changed lines | 1 s | 86.92 / 92.91 / 455.54 | 355.24 / 394.87 / 403.23 | 0 / 0 | 2026-12-13, a77cdb08 |
| Idle daemon memory | Under 50 MB | 28.90 MB | 30.69 MB | 0 / 0 | 2026-12-13, a77cdb08 |

- **Not met:** the p95 of indexed jumps, also in Kubernetes, where three runs had a p95 of 72 to 109 ms.
- **Not met everywhere:** resolving a file with its lists. In 248 of 297 large files of C# projects the
  size of Mono's class libraries it takes longer, up to 128 ms¹, and in a few files of Kubernetes and
  TypeScript (2026-12-26, 4e8a2484). With a precise index, 5,000 lines of a large C# test take 30 ms¹,
  and the first read of a Go file whose names are in another module 41 to 49 ms¹ (2026-12-28 and 29).
- **Finding a name** was measured in Django 5.1 (6,798 files, 38,000 names) and in a Rust tree of 66,542
  files with 820,000 names, where it was 84 / 111 / 175 in an earlier run and *Find a file* 48 / 100 / 105.
  It adds no memory: with the index and after use the daemon took 1,445 to
  1,517 MB¹ in Rust, 1,472 to 1,669 MB without this, and 42 to 45 MB with either once the window had closed.
- Scrolling counts the main-thread work of the application. No row was blank.
- The location list is timed over MCP `show`, without a model's own time.
- Idle memory is the daemon alone after 75 s without activity. After work on 8,000 indexed Rust files it
  was 27.7 MB (2026-12-25, 2e88b36b).

## Very large repositories

Targets for up to 400,000 files, measured¹ on 2026-12-29 (#1127). The first three rows and the last
four are from a faster cloud machine (ab27a3e2). Linux has 91,166 files, 98,444 in those rows, and
Kibana 143,314. The largest tree is generated.

| Budget | Target | Linux | Kibana | 400,001 files |
| --- | --- | --- | --- | --- |
| First source, from the start of `rvw` | 1 s | 0.38 s | 0.47 s | 0.55 s |
| Explorer | 3 s | 0.98 s | 1.58 s | 2.16 s |
| `rvw <folder>` returns | 3 s | 0.75 s | 1.47 s | 2.38 s |
| Sent to the page with the explorer | 2 MB | 0.9 MB | 0.9 MB | 0.9 MB |
| *Find a file*, first match | 500 ms | 0.14 s | 0.37 s | 0.46 s |
| Submit 300 changed files | 1 s | 0.25 s | 1.0 s | 0.9 s |
| `j`, median | 150 ms | 56 ms | 86 ms | 94 ms |
| Daemon before the parser has its index | 500 MB | 86 MB | 157 MB | 335 MB |
| Daemon 80 s after the window closed | 50 MB | 42 MB | 41 MB | 42 MB |
| Until the page has an edit, median | 8 s | — | 2.8 s | 6.6 s |
| Until the page has an edit, slowest | 8 s | — | 7.0 s | **Missed:** 9.8 s |
| Back at the window after an edit, median | 2 s | — | — | 1.5 s |
| Processor while a window watches | 40% of a core | — | 25% | 35% |

- **Not met:** the first search result of a rare name takes 2.0 s in Linux and 0.6 s in Kibana, against
  200 ms, because all files before it are read (2026-12-28, 2452e1ab).
- **Not met:** the first `j` in a working tree with 30,000 changed files takes 187 ms¹, against the 150
  of a cold file, because the daemon compares all of them first (2026-12-28, 3dee7dc6).
- With 400,001 files the slowest edit and the processor cannot both keep their targets. Looking more
  often gave 7.9 s and 43 to 52% of a core.

## Index size

One side of a comparison is indexed up to an estimated 2.5 GiB, which is enough for the whole of
Kubernetes. Files after the cap have no navigation ([what a reader
sees](parser-support/every-language.md#large-and-unreadable-files)). The daemon keeps the indexes of two
comparisons, and drops the one that no window shows when all together are above 5 GiB.

| One side¹ (2026-12-26, 4e862eea) | Files indexed | Peak memory | Build |
| --- | --- | --- | --- |
| Kubernetes 1.34.0 | 16,133 | 1,376 MB | 18.2 s |
| TypeScript 5.7.2 | 37,598 | 990 MB | 34.5 s |
| CPython 3.13.1 | 3,016 | 487 MB | 7.6 s |

Two very large comparisons on screen at once, such as Kubernetes and Linux, take 5 GB (2026-12-26,
627706c9). With less memory left the system ends the daemon.

## Other budgets

| Budget | Target | Latest | Measured |
| --- | --- | --- | --- |
| Client JavaScript at startup, compressed | Under 200 KB | 155,562 bytes at gzip level 9 | 2026-12-29, 26c6dfbf |
| Setup from install to first review | One command, `rvw install`, no configuration | Passes in every `make acceptance` run | — |

The JavaScript figure counts the startup bundle, without Electron, CSS and frames that load separately.

These have no budget, and are here because a limit or a default rests on them:

- **Large text files** (16 MB, 500,000 lines, 2 MB for a line): 14 MB opens in 78 to 278 ms¹, 3.3 s with
  all lines in another order, and a line of 2 MB in 1.9 s (2026-12-28, #1089).
- **Colours without a grammar** (10 s of processor time for a file): 5,000 lines take 0.2 to 1.3 s¹, and
  the text is there before them (2026-12-26).
- **Moved files** (a million pairs, 64 MB): 10,000 moved files take 0.72 s¹ the first time (2026-12-29,
  #1116).
- **`index.rebuild_seconds`** at 30, with an edit every two minutes: rust-analyzer has a current index
  36% of the time and a Go project of 17,000 lines 74%¹ (2026-12-28).

## Not yet measured

- **Dictation:** first partial text within 500 ms of starting to speak, with a local provider. Voice is
  not built.
- **Other browsers:** the viewer budgets apply in Electron and in a paired browser (Chromium, Firefox,
  WebKitGTK, Safari on macOS). Only Chrome and Electron have been timed.
- **macOS:** nothing here has been timed on macOS hardware. macOS CI runs the workflows untimed.

## Navigation accuracy bar (proposed)

The bar a language must meet to be called first class. No language has been measured against it yet; the
sample so far is pooled across ten languages.

- Wrong jumps stay under 1% of jumps made. The share of identifiers that jump at all is reported, with no
  bar.
- For names defined in the repository, the right definition is jumped to or listed first in at least 85%
  of cases, and jumped to or in the first five in at least 95%.
- Names defined outside are reported as outside, or shown as clearly marked best matches, in at least
  90%. The warm lookup time is the fetched-list row above.
- The error rate is counted over jumps, not all identifiers, so refusing to jump cannot pass. No wrong
  jump in 200 shows only under 1.5%; showing under 1% takes at least 300 jumps per language with none
  wrong. The first 200 per language find the kinds of failure.
- A person settles an answer in doubt. References, and go to implementation where it exists, are measured
  separately with no threshold yet.

Latest pooled sample (2026-12-13, a77cdb08): 368 hand-checked uses on changed lines in ten languages gave
172 direct jumps with 0 wrong. Of 265 names defined in the repository, 244 (92%) were first and 260 (98%)
were in the first five. Of 103 external names, 60 (58%, under the 90% bar) were flagged.
