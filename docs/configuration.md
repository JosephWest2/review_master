# Configuration

Defaults come first: Review Master is meant to be right for most people with nothing changed. But
people differ in small ways, so everything that could reasonably be a preference is a setting.

The way to change a setting is to ask. You tell a coding agent, or the built-in assistant, what you
want ("open files in split view", "stop notifying me about non-blocking reviews", "make the undo
window 30 seconds") and it makes the change. Every setting can be read and changed through the CLI
and through MCP, and is described well enough for a model to find the right one from a loose
description. There is also a settings page in the UI, kept small.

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

**Find.** A search takes ordinary words and returns the settings that match, each with its key, its
current value, its default, what it accepts and its description.

```
$ rvw config search "side by side"
viewer.default_layout = "unified"   (default)
    How a changed file is shown when it opens.
    Accepts: "unified", "changes_only", "split"
viewer.split.sync_scroll = true     (default)
    In split view, scroll both sides together.
```

**Change.** Several changes can be made in one call. Each is validated, and the reply shows the
value before and after.

```
$ rvw config set viewer.default_layout=split notify.non_blocking=false
viewer.default_layout   "unified" -> "split"
notify.non_blocking     true -> false
```

A value that is not accepted is refused with the list of values that are. Nothing is half-applied.

**See and undo.** Every change is logged with who made it (which agent session, the settings page,
or the file), when, and the old and new values. The UI shows a brief notice, "2 settings changed by
claude-code", with an undo. `rvw config log` lists changes, each with an id. `rvw config undo`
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

The built-in assistant has the same two tools, so "make the font a bit bigger" in the chat panel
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
- A review records the policy and rubric it was submitted under. Its header says so when they
  differ from the defaults, from the repository's own policy or from what they are now, and names
  who changed them and when. So rules loosened just before a submission show on that review, and
  you can always see what rules a given response was given under.

**Keys are write-only.** A provider key is a setting like any other and an agent can set it. But
its value is never returned, by any path: not by `find_settings`, not by `rvw config get`, not by
the settings page, and not in the change log, which records only that a key was set. A key is
stored with the address it was entered for and is sent nowhere else. Changing a provider's
address does not carry the key along: it is entered again for the new address. From the CLI a key can be read from standard input so that it does not appear in
the command line.

## Layers

A setting's value comes from the first of these that has one:

1. **This window**, for view state that belongs to one file or one review, such as a fold or the
   comparison chosen. Not stored. A toggle such as split view is not this: changing it changes
   your setting.
2. **Your setting for one repository.**
3. **Your setting for everything.**
4. **The repository's own file**, `.review-master/config.toml`, for the settings a project may set
   for everyone who reviews it. It is read from the default branch, never from a change under
   review. It may set review policy and view defaults: the rubric, which paths need a
   blocking review, a suggested layout. It may also carry guidance and option sets, which reach
   agents only in the way described under
   [What agents are told](#what-agents-are-told-is-configuration-too). It cannot set anything that runs a tool, names a
   provider or an address, or changes keys, because a repository you opened to look at is
   untrusted and so is its settings file. See
   [review-model.md](review-model.md#changing-the-rules).
5. **The built-in default.**

For policy that a repository sets to be stricter (for example, paths that always need a blocking
review), the stricter value wins whatever the order.

`rvw config get` says which layer a value came from.

## The file

Your settings are stored in one plain text file in your config directory. It holds only the values
you changed, so an empty or missing file means all defaults.

```toml
[viewer]
default_layout = "split"

[notify]
non_blocking = false

[repo."/home/me/dev/app"]
viewer.fold_unchanged = true
```

A repository is named by the path of its main working tree. Its other worktrees are the same
repository and take the same settings.

You can edit it by hand or keep it in version control. The daemon notices edits and applies them
without a restart. An edit that fails validation is reported and the previous value is kept. Keys
are not kept in this file. They are in the system keyring.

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
  { id = "approve", label = "Approve", go_ahead = true },
  { id = "reject", label = "Request changes" },
]

[options.sets.seen]
options = [{ id = "seen", label = "Seen" }]

[options.sets.ship_behind_flag]
description = "For risky changes: offer shipping dark as a middle path."
options = [
  { id = "ship", label = "Ship", go_ahead = true },
  { id = "flag", label = "Ship behind a flag", go_ahead = true },
  { id = "hold", label = "Hold" },
]

[options.default]
blocking = "approve_or_reject"
non_blocking = "seen"
```

The first two sets and the defaults are built in. The third is one a person added. Adding a set,
changing a label or changing which set is the default is an ordinary settings change.

**The guidance.** Everything Review Master says to an agent is text held in the registry, with a
built-in default:

| Text | Where the agent meets it |
| --- | --- |
| The server's instructions | Given to the client when the MCP server connects. A short account of what Review Master is for and when to use it. |
| Each tool's description | In the agent's tool list |
| The CLI's help | `rvw help` and each command's `--help`, which say what the tool descriptions say |
| The guidelines | Returned by `get_guidelines`: the rubric, the suggested note length, the option sets, and how the loop is meant to go |
| The wording of warnings | In tool results |

You can add to any of these or replace it. "Tell agents to always offer a *Seen* option on
documentation changes" is a sentence added to the guidelines. Someone who works differently can
rewrite the whole account of when to submit a review. Long texts are kept as markdown files in
your config directory, so they are comfortable to edit, and `rvw guidance show` prints exactly
what an agent is told, for you or for one repository, so there is never a question about it.

A repository can carry its own guidance and option sets under `.review-master/`, read from the
default branch like its rubric. *(Proposed, after an outside review on 2026-12-11.)* They reach an
agent in one place only:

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
model of reviews, threads and responses. Those are the contract that agents, plugins and the UI
share, and they change by version, not by setting. The line between the two is in
[D19](decisions.md#d19-mechanism-in-the-core-behaviour-in-configuration).

## The settings page

The page is small on purpose.

- A search box at the top, using the same search as the CLI.
- The handful of settings most people change, grouped under a few headings.
- A *Modified* view: only what differs from the defaults, each with a reset.
- Every setting shows its key, so you can name it to an agent.
- The recent change history, with who made each change and an undo.

Everything else is reached by search, or by asking.

## Plugins

A kind added by a plugin declares its settings in its manifest. They join the registry under the
plugin's name and get the same search, commands, tools, validation and page as built-in settings.
See [extensibility.md](extensibility.md#plugins).

## Stability

Agents and files refer to settings by key, so keys are stable. When a setting is renamed, the old
key keeps working as an alias and `rvw config` says what it became. When a setting is removed, the
file entry is reported, not silently ignored.
