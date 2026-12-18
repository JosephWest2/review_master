# Worked example

These examples show three kinds of old material under the owner's rule. The rule is in
`AGENTS.md`, under "Writing the documents". Sources are at `b7d8fa01`.

## 1. A design passage that disappears

**The source.** `code-intelligence.md:601–676` is 76 lines of C++ lookup rules. They are part of
one 107-line paragraph under "Tier 0: the parser". The passage reads as general C++ lookup:

> Inside an out-of-line definition such as `int detail::Reader::run()`, lookup checks local
> scopes first, including the function's own template parameters, then `detail::Reader`,
> `detail` and its parents. …

**What the code does.** These rules apply only to one check: whether a C++ condition such as
`if (Number(*value))` declares a variable. `extract/conditions/aliases.rs` holds that check, and
the tests in `navigation_sources.rs` state it. Ordinary navigation does not follow the rules.
Reading `extract.rs` and `resolve.rs` shows that `helper()` inside `int detail::Reader::run()`
jumps to the global `helper`, not to `detail::helper`. This was read from the code, not run, and
W6 checks it with a fixture.

**What remains.** The 76 lines leave nothing on any general page. Lines 601–619 and 649–670 become
a status on the existing row `cpp.def.grouped-condition-declarator`: **works**, with its tests.
Four smaller spans become statuses on their own rows: 620–630 (prototype parameters), 638–640
and 644–646 (callback typedefs) and 671–673 (a comment between `#` and the directive). The fixture
may add one new row, for the failure the old text hid:

| Case | You get | Status |
| --- | --- | --- |
| A call inside an out-of-line member body, `int detail::Reader::run() { return helper(); }`, with `helper` declared in `detail` and globally | a jump to the global `helper` | known failure, if `cpp/out-of-line-body-lookup.cpp` confirms it |

**What goes.** The owner, namespace, directive and macro rules are mechanism, and the code states
them. So is the callback typedef retry (631–648 apart from the spans above), which the
`navigation_sources.rs` tests state. The clauses about class-template inline methods and
template-template parameters (620–622) have no test and serve only the condition check.

## 2. A product page as it will read

[example-using.md](example-using.md) is `using.md` in full, written from its spec and checked
against the code. It replaces the product parts of `ui.md` (1,051 lines), `review-model.md`,
`configuration.md`, `zero-setup.md` and `offline-reference.md`. Each area gets a few bullets on
what a person can do. The key table, the layout picture and the interaction mechanics are left
out: `?` in the app lists every command and its key, and the desktop tests cover the behaviour.
The page shows nothing unbuilt in the present tense, and one line points at `planned.md`.

## 3. A decision in the new form

`decisions.md:294–330` (D9, "Git library", proposed) was 37 lines, mostly a survey of libraries.
On `decisions/platform.md` it becomes:

> ## D9: Reading repositories
>
> **Decision.** Git does revisions, merge bases, objects, the index, attributes, ignore rules and
> the pin refs. The daemon reads working-tree files itself. The gitoxide crates (`gix-hash`,
> `gix-object`, `gix-imara-diff`) decode, hash and diff. Every Git call runs hardened
> (`security.md`).
>
> **Status.** Accepted as built, 2026-12-17.
>
> **Reason.** Git is complete and correct for every repository format. One batched process avoids
> a process per read, and a stalled read can be stopped, even during pack decompression. Reading
> the working tree through Git could run a configured clean filter, so the daemon opens those
> files itself, without following symlinks.
>
> **What would change it.** Nothing foreseen.
>
> **Alternatives.** gitoxide for all reads, with Git as the fallback: incomplete for reftable,
> partial clones and SHA-256 when compared. libgit2: a C dependency whose repository handle is
> hard to share across threads.

`crates/git` confirms it: `command.rs` runs `rev-parse`, `merge-base`, `cat-file --batch`,
`ls-files`, `check-attr`, `for-each-ref` and `update-ref --stdin`, and
`repository/worktree.rs` opens working-tree files with `openat`. The spec in
`specs/decisions-platform.md` states the same.
