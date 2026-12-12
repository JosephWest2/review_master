# Out of the box

Review Master should work the first time it is used, with nothing configured. This is a requirement
of the same rank as speed. This document says what that means in practice and lists every place
where setup could creep in, with the default that removes it.

## The rule

**Every feature has a default that works with no configuration.** Settings exist, and there can be
many of them, but none is required. A feature that cannot work without setup has to justify itself
here, and the setup has to be one step.

Three consequences:

- **Nothing to install besides Review Master.** No compiler, no language toolchain, no language
  server, no grammar packages, no runtime. You can review Java on a machine that has never had a
  JDK.
- **Nothing to declare.** You never tell it what language a repository uses, where its source roots
  are, or how it builds.
- **Few controls, good defaults.** The UI shows what a review needs and little else. Options are
  remembered when you change them and are otherwise out of sight.

## What happens on a new machine

```mermaid
flowchart TB
    i1["Install one binary"] --> i2["Run: rvw install"]
    i2 --> i3["Detected agent clients get the MCP server added<br/>after you confirm"]
    i3 --> i4["The daemon is registered to start on demand<br/>the UI opens once, pairing the browser"]
    i4 --> u1["An agent calls submit_review with a repository path"]
    u1 --> u2["The daemon starts if it is not running"]
    u2 --> u3["The repository is registered automatically"]
    u3 --> u4["Languages are detected per file<br/>grammars are built in"]
    u4 --> u5["The agent posts a link"]
    u5 --> u6["You open it: diff, highlighting, go-to-definition all work"]
```

`rvw install` is the only setup command. It finds the agent clients on the machine and adds the MCP
server to each, registers the daemon to start on demand, and opens the UI once so that the browser
is paired. It asks before changing another program's configuration, and each part can also be done
by hand.

### The daemon's lifecycle

A daemon that the MCP shim simply spawned would inherit the agent's environment and sandbox, and
might be killed when the agent's session ends. So the daemon is a per-user service (a systemd user
unit, a launchd agent) with socket activation: the system starts it on the first connection, in the
user's own environment. If no service manager is available, the shim starts it detached, under a
lock so that two shims cannot start two daemons. The shim and the daemon exchange versions when they
connect, and a shim that is newer than the running daemon restarts it.

## Where setup could creep in

| Area | Default, with no setup | Optional |
| --- | --- | --- |
| **Languages** | Every file's language is detected from its name, extension and first line. Grammars and queries for all supported languages are compiled into the binary. | `.gitattributes` overrides are honoured. |
| **Navigation** | Go-to-definition, go-to-implementation, find-references and outlines come from the built-in parser tier for every supported language. No toolchain is used. | More precision from a precise index. One that already exists in the project is used automatically. Where a language tool and a built project are already on the machine, building one is offered in one click. See [code-intelligence.md](code-intelligence.md#using-what-is-already-there). |
| **Repositories** | A repository is registered the first time an agent submits a review for it, or the first time you open it with `rvw`. | Restrict the daemon to listed directories. |
| **The daemon** | `rvw install` registers it as a per-user service that the system starts when something connects. A fixed default port. If the port is taken, it says so clearly and does not move, because moving would break links. | Change the port. Run it by hand. |
| **Credentials between agent and daemon** | A token is generated on first run and read by the shim. You never see it. | |
| **The browser** | `rvw install` opens the UI once, which pairs the browser with the daemon. Links work from then on. | |
| **Exploring** | `rvw .` opens the current directory, the way `code .` does, with nothing prepared and no agent involved. It works on any directory, in a git repository or not. | |
| **Uncommitted work** | An agent can submit a dirty working tree. Nothing has to be committed first. | |
| **Knowing something arrived** | A desktop notification for blocking reviews and questions. | Notification rules. |
| **Priority rubric and gate** | Built-in defaults. | Per-repository overrides under `.review-master/`. |
| **Appearance and keys** | A light and a dark theme following the system setting. Nothing to learn before starting: pointing and scrolling work as on a web page, and `?` lists the keys. | Themes. Rebinding any key. |
| **Assistant** | Off until you connect it, which is one click: the chat panel lists the ways available on this machine and you pick one. A key or a login found on this machine is never used until you have picked it yourself. See below. | Any provider and model. |
| **Voice** | The best available speech provider for the platform is chosen automatically. See [voice.md](voice.md). | Any provider, microphone, language and clean-up behaviour. |
| **Settings** | No configuration file needs to exist. | Every setting can be changed by asking an agent, with `rvw config`, on the settings page, or in a file. See [configuration.md](configuration.md). |

## Connecting the assistant

A model has to run somewhere, so the assistant is the one feature that cannot work with no step at
all. The aim is that the step is a single click and that nothing is ever used without you choosing
it.

The first time you open the chat panel, it shows the ways to connect that are available on this
machine, and you pick one:

| Choice | Offered when | What it uses |
| --- | --- | --- |
| **A coding agent you already use** (Claude Code, Codex, Antigravity) | Its command is installed | That agent's own command-line client, run by Review Master. It uses the login and the subscription you already have with it. No key. |
| **The key in your environment** | `ANTHROPIC_API_KEY` or `OPENAI_API_KEY` is set | That key, with the provider's API directly |
| **A local model** | A local model server answers on its default port | That server. Nothing leaves the machine when the model itself runs there. Some local servers can also pass requests to hosted models, so the panel shows which model is in use. |
| **Paste a key** | Always | A key you enter, kept in the system keyring |

**Nothing is taken.** A key or a login that exists on your machine was put there for some other
purpose, and Review Master does not help itself to it. Until a connection is chosen, the
assistant makes no calls.

**The first use is your pick.** A credential that Review Master found on the machine (one of the
two environment variables, or an installed coding agent's login) is used for the first time only
when you pick it in the panel. This is the one choice an agent cannot make for you. After that,
which connection and which model are in use are settings like any other, and an agent you ask
can switch among the connections you have made. A key that you paste, or that you give to an
agent to set, was given for this purpose and needs no second step.

**What "available" means, exactly.** To build that list Review Master checks three things and
nothing else:

- whether the two named environment variables are set. It notes the name only. A value is read
  at the moment that option is picked, and not before;
- whether the named agent commands are on the `PATH`;
- whether a local model server answers on its default port.

It does not search the disk. It does not read other programs' configuration files, credential
stores or keychains, or shell history. It does not look for keys under other names.

**Keys from the shell.** The daemon runs as a service and usually does not see variables
exported in a shell profile. The `rvw` command does, because you run it in your shell. So when
`rvw` opens a window it tells the daemon which of the two names are set, without their values,
and the option appears in the list. If you pick it and the daemon cannot see the variable
itself, the panel shows the one command that hands the key over from your shell:
`rvw assistant connect --from-env ANTHROPIC_API_KEY`. The daemon accepts that command only for an
option you have just picked in the panel, so running it is not a way round the pick.
`rvw install` asks nothing about keys and copies nothing.

**Using a coding agent you already have.** This is the option that needs no key at all, and it
lets the assistant run on a subscription. Review Master starts the client with provider keys
removed from its environment, because a client that finds an API key there may bill that key
and not the subscription, which is not what was picked. It works differently from the others,
and its limits are described in [assistant.md](assistant.md#through-a-coding-agents-client). Whether it can be offered
for each agent depends on that agent's terms, which is recorded in
[decisions.md](decisions.md#d10-assistant-runtime).

## What stays optional on purpose

The attached index and the live language server need a toolchain, because precise type-aware
analysis needs one. They are extras for people who want them. Nothing in the normal review flow
depends on either, and the UI never stops to ask for them. The most it does is a small offer
beside a best-match result, where a precise answer could be had in one click.

## Keeping it true

- The test for every milestone is run on a clean machine image with no toolchains installed.
- A change that adds a required setting, a required install or a first-run question is treated as a
  regression.
- The built-in parser tier is measured per language (see
  [code-intelligence.md](code-intelligence.md#measuring-it)), because "works out of the box" only
  counts if what works is good enough to rely on.
