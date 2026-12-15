# Configuration

Defaults come first: Review Master is meant to be right for most people with nothing changed. But
people differ in small ways, so everything that could reasonably be a preference is a setting.

Ask a coding agent to open files in split view, stop notifying you about non-blocking
reviews or make the undo window 30 seconds. It can find settings by description and
change them through the CLI or MCP. You can also use `rvw config` directly. The viewer
shows changes as they happen and offers undo. [Settings](ui.md#settings) lets you
change the reader's appearance and inspect the rules saved with a review revision.
A general settings editor and the built-in assistant are planned.

## One registry

Every setting is declared once, in a registry inside the daemon. A declaration has:

| Field | Purpose |
| --- | --- |
| Key | A stable dotted name, such as `viewer.default_layout` |
| Type and allowed values | For validation, and so a caller can be told exactly what is accepted |
| Default | The value used when nothing is set |
| Description | One or two plain sentences, written so that a model can match a request to the setting |
| Also known as | Other words people use for it ("side by side" for split view) |
| Scope | Whether it can be set for you, for one repository, or both |
| Secret | Whether the value is a credential, which is stored in the system keyring and never shown |

Everything else is produced from the registry: the CLI's `config` commands, the MCP tools, the
settings page, the reference documentation, validation, and the configuration file's format. A
setting cannot exist in one of those and be missing from another.

```mermaid
flowchart TB
    subgraph ways["Ways to change a setting"]
        direction LR
        w1["A coding agent<br/>over MCP or the CLI"]
        w2["The CLI<br/>rvw config"]
        w3["The built-in assistant<br/>in the chat panel"]
        w4["The settings page"]
        w5["Editing the file"]
    end

    reg["Settings registry<br/>keys, types, defaults, descriptions"]
    val{"Valid?"}
    apply["Applied at once<br/>logged with who, old and new"]
    live["Every open window updates<br/>a notice shows the change, with undo"]
    err["Refused, with the allowed values"]

    w1 --> reg
    w2 --> reg
    w3 --> reg
    w4 --> reg
    w5 --> reg
    reg --> val
    val -->|"no"| err
    val -->|"yes"| apply
    apply --> live
```

**The rule for the code.** Nothing reads a constant that a person might want to change. Timeouts,
limits, thresholds, key bindings, colours, default views and wording choices are registered
settings with defaults. If a value is hard-coded, that is a decision that it should never vary.

## Changing settings by conversation

An agent needs three things to do this well: to find the setting, to know what values it takes, and
to see what happened.

**Find.** A search takes ordinary words and returns matching declarations, their current values
and the layers that supplied them. The CLI accepts `rvw config` commands and
`rvw guidance show` without a session. A change then records `command_line` as its
source (proposed). The terminal alone cannot identify who ran the command. With
`RVW_SESSION`, `--session` or `caller`, the log names the agent session. Commands print JSON. For example, `rvw config search
"side by side"` finds both the layout and the scrolling setting.

**Change.** `rvw config set viewer.default_layout=split notify.non_blocking=false` changes
two settings together. The result has one id, a `changes` array with each effective
`before` and `after` and the stored layer's `old` and `new`, and a `restart` flag.
When a repository change selects another branch, `before` uses the previous branch.
`after` and the warnings use the newly selected branch. This applies to undo and to
hand edits, including edits made while the daemon was stopped. If a checkout named
in the file cannot be opened, the daemon warns and still applies the user settings.
A null layer value means there is no override. An unchanged batch returns id zero.
Use JSON for arrays and objects. A bare word is a string. A value of `-` reads text from
standard input. The ordinary `--input` form accepts a JSON object too.

The whole batch is validated before applying it. A refused value comes with the accepted
values. New operations see changes immediately. Holds already issued keep their deadlines.
Changes to the port and connection budgets take effect on daemon restart. The declaration
and change result mark these with `restart: true`. Clients find the running daemon
through its private socket and use the port it reports. At startup, an explicit
`server.port` takes precedence over `RVW_PORT`, then the built-in default applies.
If the file is invalid at startup, the last valid setting in this daemon's data
directory still applies. Unsetting the port restores the environment fallback.
An old MCP entry with a pinned port cannot move a running daemon. Setting an occupied
port reports the conflict. If another program takes the port after shutdown, use
`rvw config set server.port=0` to recover on a free port, or choose a specific free port.

**See and undo.** Each change records its source, time, and old and new values. Open
windows show who changed which settings and offer **Undo** for that change.
`rvw config log` lists changes, each with an id. `rvw config undo`
reverts the most recent one, or the one whose id is given, which is what to use when several
agents are changing things. Undoing a change puts the old value back only if the setting still has
the value that change gave it. If something has changed it again since, the undo is refused and
names the later change. A key is never kept after it is replaced, so undoing a change of key
removes the new one and does not bring the old one back.

### The commands

| Command | Does |
| --- | --- |
| `rvw config search <words>` | Finds settings by description |
| `rvw config get <key>` | Shows a value, its default, and which layer it comes from |
| `rvw config set <key>=<value> ...` | Changes one or more settings |
| `rvw config unset <key>` | Returns a setting to its default |
| `rvw config list --modified` | Shows only what differs from the defaults |
| `rvw config schema --json` | Prints the whole registry, for tools |
| `rvw guidance show [--repo <path>]` | Prints exactly what an agent is told: the server's instructions, the tool descriptions and the guidelines |
| `rvw config log`, `rvw config undo [id]` | Shows the change history; reverts the most recent change, or the one named |

### The MCP tools

Two tools, so that the agent's tool list stays short:

| Tool | Purpose |
| --- | --- |
| `find_settings` | Takes words or keys. Returns matching settings with current value, default, accepted values and description. |
| `change_settings` | Takes a list of changes, and an optional repository to scope them to. Returns before and after for each, or why it was refused. |

The proposed wire fields are `query` (words), `keys` (an array of names), `modified`
and optional `repo` for a search. A change takes optional `repo` and
`changes`, for example `[{"key":"review.undo_ms","value":30000}]`. Omit the value or
use null to unset it. A CLI `--repo` selects the same layer. The schema labels proposed
names and defaults, including the inline assistant settings. Assistant and viewer
preferences are stored for those features as they arrive.

The planned built-in assistant has the same two tools, so "make the font a bit bigger" in the chat panel
works the same way.

## Who may change what

Anyone who can reach the daemon can change any setting, and the change applies at once. That
includes coding agents, and it includes the settings that govern reviews: review policy, the rubric,
which changes need a blocking review, the model and speech providers. There is no confirmation
step. Asking an agent to change something and then having to approve it would defeat the purpose.

This includes the connection the assistant uses. The assistant is off until one is set up, by you
in the chat panel or by an agent changing the setting. See [D12](decisions.md#d12-settings).

What stands in for a confirmation is that nothing changes out of sight:

- Every change raises a notice in the UI saying what changed and who changed it, with an undo.
- Every change is in the log, and `rvw config undo` reverts it.
- A review records the policy and rubric saved with each revision. Open *Settings* in the
  header to inspect differences from the built-in and repository values. Use the saved
  change ids with `rvw config log` to see who made a change and when. A comparison with
  current settings in the header is planned.

**Keys are write-only.** A provider key is a setting like any other and an agent can set it. But
its value is never returned, by any path: not by `find_settings`, not by `rvw config get`, not by
the settings page, and not in the change log, which records only that a key was set. A key is
stored with the address it was entered for and is sent nowhere else. Changing a provider's
address does not carry the key along: it is entered again for the new address. From the CLI a key can be read from standard input so that it does not appear in
the command line.

The proposed key is `assistant.api_key`. Set `assistant.address` first or in the same
batch. Use `rvw config set assistant.api_key=-` with standard input. A set key appears
as true and an absent key as null. The system keyring holds the address and key together.
When a batch also changes the settings file, the daemon prepares the file before changing
the key. If the new settings do not fit, the current key stays in place. An independent
change made while the keyring is busy also goes into the prepared file.
The daemon gives the keyring helper five seconds, including time spent waiting for an
unlock prompt. On timeout it stops the helper, reports the failure and leaves the batch out
of the settings file and log. If the system service received a request without replying,
unlock it and repeat the change to confirm the credential. Other repositories and settings
remain usable. There is no plaintext fallback or automatic import from the environment.
No model connection is made.

Editing the address by hand immediately detaches the old key. The daemon records the
new address and the removal together, then tries to delete the old key in the background.
If the keyring is unavailable, the old entry can remain there but stays inactive even
after a restart. Use `rvw config unset assistant.api_key` to retry deletion or set a
new key for the new address.

## Layers

A setting's value comes from the first of these that has one:

1. **This window** for the current view. For example, split view and changes-only
   apply as you move between files in a review. Use `viewer.default_layout` to
   change how a new review opens. The browser remembers wrapping separately.
2. **Your setting for one repository.**
3. **Your setting for everything.**
4. **The repository's own file**, `.review-master/config.toml`, for the settings a project may set
   for everyone who reviews it. It is read from the default branch, which a setting
   can override independently of the change under review. It may set review policy and view defaults: the rubric, which paths need a
   blocking review, a suggested layout. It may also carry guidance and option sets, which reach
   agents only in the way described under
   [What agents are told](#what-agents-are-told-is-configuration-too). It cannot set anything that runs a tool, names a
   provider or an address, or changes keys, because a repository you opened to look at is
   untrusted and so is its settings file. See
   [review-model.md](review-model.md#changing-the-rules).
5. **The built-in default.**

For policy that a repository sets to be stricter (for example, paths that always need a blocking
review), the stricter value wins whatever the order. Required blocking and required reading win
over false. Blocking paths combine with the user layer. A path matches an exact name
or its descendants. Deletions count, and an incomplete listing is treated as a match.
A submission saves its policy and rubric. Each revision records the rules in effect at
revision time and whether they require blocking for that snapshot or comparison.
Changing a pending review's [mode](review-model.md#modes) uses that saved requirement
and keeps its resolved choices, even if the settings have changed since submission.
The owner can see the selected branch and commit, whether a configuration
file was present, and whether a branch override was used. When the branch was overridden,
the daemon also reads the ordinary default branch for comparison. The record includes the
original source, built-in and repository values for comparison, and the relevant settings
change ids for looking up who made a change and when. Missing sources are recorded as null.
An unreadable configuration entry still counts as present. If the tree could not be
inspected, `config` is null. Warnings from the original branch appear alongside those
from the selected branch on the receipt, revision and owner stream. Their `repository`
section marks them with `original: true` and includes the branch and commit when known.

`rvw config get` says which layer a value came from.

## The file

Your settings are stored in `review-master/config.toml` in the platform configuration
directory (XDG config home on Linux and Application Support on macOS). It holds only the values
you changed, so an empty or missing file means all defaults.

```toml
[viewer]
default_layout = "split"

[notify]
non_blocking = false

[repo."/home/me/dev/app"]
viewer.fold_unchanged = true
```

A repository is named by the canonical path of its main working tree. For a bare repository
the name is the canonical path of the bare Git directory itself. All linked worktrees share
that repository's settings. Undo and hand edits can read policy from the bare directory
even after the last worktree is removed.

You can edit it by hand or keep it in version control. The daemon notices edits and applies them
without a restart. The daemon checks every half second and on settings requests. An invalid edit leaves
the previous values in force. Settings reads report `file_error` and writes wait for a
valid file. The next successful command edit rewrites TOML, including formatting and
comments. Long or multiline guidance is saved in Markdown files beside the TOML and
referenced as `{ markdown = "name.md" }`. Keys
are not kept in this file. They are in the system keyring.

When a hand edit changes repository overrides, the daemon records the commits
selected by the old and new settings as it applies the edit. For edits made while
the daemon was stopped, this happens at startup. A missing branch stays missing
for that comparison. One background task reads the settings at those commits so
startup and submissions in other repositories can proceed while Git is busy.
The change keeps its original id and time. `rvw config log` waits for comparisons,
and the notice stream delivers changes in order once their comparisons are ready.
After a restart the daemon resumes unfinished comparisons with the same commits.

If the daemon cannot establish a historical value, the change lists the affected
fields (`before`, `after` or both) in `history_unavailable` and sets them to null.
This can happen when Git has pruned an object, the repository uses reftable, or an
older daemon left a comparison without commit ids. The stored `old` and `new`
overrides still support undo. Only the selected commit for the new settings
supplies repository warnings for the edit.

## What agents are told is configuration too

Review Master is built like a shell: a small set of fixed mechanisms, and around them behaviour
that is data you can change. How people work with agents is changing quickly, and the way this
tool is used a year from now will not be the way it is designed today. So the parts most likely to
change are not compiled in. Two of them matter most.

**The option sets.** The answers a review can offer
([review-model.md](review-model.md#responding)) come from named sets that are settings. The MCP
server gives the sets to the agent as starting points, and the agent uses one by name, adapts one,
or sends options of its own. They are examples and defaults, not a closed list.

```toml
[options.sets.approve_or_reject]
options = [
  { id = "approve", label = "Approve" },
  { id = "reject", label = "Request changes" },
]

[options.sets.seen]
options = [{ id = "seen", label = "Seen" }]

[options.sets.ship_behind_flag]
description = "For risky changes: offer shipping dark as a middle path."
options = [
  { id = "ship", label = "Ship", detail = "Release this version to everyone." },
  { id = "flag", label = "Ship behind a flag", detail = "Leave the feature off by default." },
  { id = "hold", label = "Hold" },
]

[options.default]
blocking = "approve_or_reject"
non_blocking = "seen"
```

The first two sets and the defaults are built in. The third is one a person added. Adding a set,
changing a label or changing which set is the default is an ordinary settings change.

Each id is local to its option set. A hook can check for a
[specific delivered answer](decisions.md#d4-enforcing-a-blocking-review).
Older saved sets can still contain `go_ahead`. Review Master ignores that field
when it reads the sets, including in settings history and undo. Loading a set
leaves the file untouched. Omit the field when defining new choices.

`review.require_read` defaults to false. When enabled, all listed items must be
checked before **any** choice can be recorded, including *Request changes* and
*Seen*. This also applies to existing revisions with the rule enabled. Answers
already held or delivered keep their original choice.

**The guidance.** Everything Review Master says to an agent is text held in the registry, with a
built-in default:

| Text | Where the agent meets it |
| --- | --- |
| The server's instructions | Given to the client when the MCP server connects. A short account of what Review Master is for and when to use it. |
| Each tool's description | In the agent's tool list |
| The CLI's help | `rvw help` and each command's `--help`, which say what the tool descriptions say |
| The guidelines | Returned by `get_guidelines`: the rubric, the suggested note length, the option sets, and how the loop is meant to go |
| The wording of warnings | In tool results |

**Coverage advice.** To skip reminders about changes outside the reading list,
run `rvw config set guidance.warnings.unlisted_changes=`. Restore the default
with `rvw config unset guidance.warnings.unlisted_changes`. The separate
`guidance.warnings.range_outside_change` setting controls advice about ranges
that show only context. Both settings are global. Give either key an empty
string in `change_settings` to hide the entire advisory, or a nonempty string
to change its wording. Setting it to `null` restores the default.

An incomplete snapshot still reports `paths_omitted`, including the side,
count and sample paths. An empty message keeps those facts visible.

The default instructions ask agents to make clear which choices let the revision land.
Edit `guidance.instructions` to change that advice in MCP initialization and CLI help.
The text returned by `get_guidelines` is configured separately in `guidance.guidelines`.
For example, `guidance.tools.record_review_decision` sets the description of the
decision tool and the matching `rvw decide` command.

You can add to any of these or replace it. "Tell agents to always offer a *Seen* option on
documentation changes" is a sentence added to the guidelines. Someone who works differently can
rewrite the whole account of when to submit a review. Long texts are kept as markdown files in
your config directory, so they are comfortable to edit, and `rvw guidance show` prints exactly
what an agent is told, for you or for one repository, so there is never a question about it.

`review.rubric` is a map of names to advice, for example
`review.rubric = { tour = "Explain where the request changes hands." }`.
The built-in advice leaves the order and section names to the author. An empty map works
too. Existing maps, including ones with three priority labels, keep their text. Keys in the
map have no effect on section titles, order or check-offs.

A repository can carry its own guidance and option sets under `.review-master/`.
The daemon reads regular blobs up to 256 KiB each from the local `origin/HEAD`, falling
back to local `main` then `master`. A user can select a local branch with
`repository.default_branch`. Without a conventional branch there is no project layer.
`guidance.md` and `rubric.md` take precedence over the corresponding project TOML
values. Only declarations marked `repository_file` are allowed in project TOML.

**Proposed, pending owner confirmation.** A bad repository file never stops a review.
Unknown, forbidden or invalid entries are skipped individually. A file that cannot be
parsed or read contributes nothing. Other valid files still apply. Symlinks, directories,
non-UTF-8 text and files over 256 KiB are refused. A missing configured branch supplies
no repository settings. Each problem appears in `warnings` on guidelines, scoped settings
commands, submissions and revisions. Warnings identify the key or file and the reason.
They are saved with the revision and sent to the owner as `settings.warning` events.
They do not count as changes for undo.

Project text is withheld from settings search and the log. The marked `repository`
section of the guidelines carries project guidance, rubric, blocking paths, option sets
and their default names. Top-level paths are local. Both lists count for enforcement.
Each list allows up to 1,024 relative paths of at most 4,096 bytes each, without control
characters, line breaks, empty components or dot segments. Project option names in the
guidelines have a `repository:` prefix. The same attribution follows selected options
in receipts and answers.

- **`get_guidelines` returns a repository's guidance in a part of its result marked as coming from
  the repository.** It is never put into the server's instructions, a tool description or the
  CLI's help. Those are given to a client when it connects, before any repository is known, and
  one session may work in several repositories. So they come from your own settings and from
  nowhere else. Text from a repository is something an agent weighs, as it would a README. It is
  not an instruction from Review Master.
- **A repository's option sets are offered beside yours**, under the repository's name. Its choice
  of default set applies only where you have not made one, as with any setting in that layer. Its
  sets are checked as a submission's options are.

This changes where a repository's text is delivered. It does not limit what you or an agent may
set.

Two notes on how this behaves:

- A client reads the server's instructions and the tool descriptions when it connects, so a change
  to those reaches sessions started afterwards. The guidelines are read when asked for, so a change
  to them is seen at once.
- Replacing a default text means later improvements to the default do not reach you. The settings
  page shows which texts differ from the defaults, and each can be reset.

**Selectors** are a third case. They are switches you define yourself for how the built-in
assistant answers, each option carrying its own piece of prompt. There are none by default. See
[assistant.md](assistant.md#selectors-your-own-switches-for-how-it-answers).

**What is not configurable.** The mechanisms: the tools' names and fields, the events, the stored
model of reviews, threads and responses. Those are the contract that agents and the UI
share, and they change by version, not by setting. The line between the two is in
[D19](decisions.md#d19-mechanism-in-the-core-behaviour-in-configuration).

## The settings page

The launcher, repository explorer and review header all open *Appearance*.
These preferences apply across repositories and update open readers immediately.

| Key | Default | Effect |
| --- | --- | --- |
| `viewer.code_font` | `Commit Mono` | Font for source, code examples and inline code |
| `viewer.code_ligatures` | `true` | Enables programming ligatures and arrows supported by the font |
| `viewer.color_scheme` | `One Dark` | Palette for the reader and syntax highlighting |

Use `rvw config get` with a key to see its choices. To change all three together,
run the following command.

```sh
rvw config set 'viewer.code_font=JetBrains Mono' 'viewer.color_scheme=GitHub Light' viewer.code_ligatures=false
```

*Reset appearance* removes the three overrides as a single change. The same
keys are available through `find_settings` and `change_settings`.

In a review, Settings also includes the read-only *Rubric and policy* record.
Changes to review defaults apply to future submissions and leave earlier records intact.

The proposed settings editor has five parts.

- A search box at the top, using the same search as the CLI.
- The handful of settings most people change, grouped under a few headings.
- A *Modified* view: only what differs from the defaults, each with a reset.
- Every setting shows its key, so you can name it to an agent.
- The recent change history, with who made each change and an undo.

Everything else is reached by search, or by asking.

## Stability

Agents and files refer to settings by key, so keys are stable. When a setting is renamed, the old
key keeps working as an alias and `rvw config` says what it became. When a setting is removed, the
file entry is reported, not silently ignored.
