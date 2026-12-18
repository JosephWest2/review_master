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
`helper()` inside `int detail::Reader::run()` jumps to the global `helper`, not to
`detail::helper`.

**What remains.** The 76 lines leave nothing on any general page. On `parser-support/cpp.md` they
become:

- a status on the existing row `cpp.def.grouped-condition-declarator`: **works**, with its tests;
- one new row, the failure the old text hid:

| Case | You get | Status |
| --- | --- | --- |
| A call inside an out-of-line member body, `int detail::Reader::run() { return helper(); }`, with `helper` declared in `detail` and globally | a jump to the global `helper` | known failure (`cpp/out-of-line-body-lookup.cpp`) |

**What goes.** The owner, namespace, directive and macro rules are mechanism, and the code states
them. The two clauses about class-template inline methods and template-template parameters have
no test, and they serve only the condition check.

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
> **Decision.** The installed Git binary does the repository reads: revisions, merge bases, raw
> objects (batched through `cat-file --batch`), index entries, attributes and ignore rules. It
> also updates the pin refs. The gitoxide crates decode commits and trees, hash and encode
> objects, and compute diffs. A working revision pins the checkout commit and keeps other
> captured content outside the repository; no commit is created. Every Git call runs hardened
> (`security.md`).
>
> **Status.** Accepted as built, 2026-12-17.
>
> **Reason.** Git reads every repository format correctly. One batched process avoids a process
> per read, and because reads run in a child process, a stalled one can be stopped, even during
> pack decompression.
>
> **What would change it.** Nothing foreseen.
>
> **Alternatives.** gitoxide for all reads, with Git as the fallback: it was incomplete for
> reftable, partial clones and SHA-256. libgit2: a C dependency whose repository handle is hard
> to share across threads.

`crates/git` confirms the decision. `command.rs` runs `rev-parse`, `merge-base`, `cat-file
--batch`, `ls-files`, `check-attr`, `for-each-ref` and `update-ref --stdin`. The gitoxide crates
in use are `gix-hash`, `gix-object` and `gix-imara-diff`.
