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
| **Navigation** | Go-to-definition, go-to-implementation, find-references and outlines come from the built-in parser tier for every supported language. No toolchain is used. | An attached index or a language server for more precision. See [code-intelligence.md](code-intelligence.md#go-to-definition-in-tiers). |
| **Repositories** | A repository is registered the first time an agent submits a review for it. | Restrict the daemon to listed directories. |
| **The daemon** | `rvw install` registers it as a per-user service that the system starts when something connects. A fixed default port. If the port is taken, it says so clearly and does not move, because moving would break links. | Change the port. Run it by hand. |
| **Credentials between agent and daemon** | A token is generated on first run and read by the shim. You never see it. | |
| **The browser** | `rvw install` opens the UI once, which pairs the browser with the daemon. Links work from then on. | |
| **Exploring** | `rvw open <repo>` shows any repository, with nothing prepared and no agent involved. | |
| **Uncommitted work** | An agent can submit a dirty working tree. Nothing has to be committed first. | |
| **Knowing something arrived** | A desktop notification for blocking reviews and questions. | Notification rules. |
| **Priority rubric and gate** | Built-in defaults. | Per-repository overrides under `.review-master/`. |
| **Appearance and keys** | A light and a dark theme following the system setting. A standard keymap that needs no learning. | Vim mode for navigating code. Themes. Rebinding any key. |
| **Assistant** | Uses credentials it can find by itself. If it finds none, the chat panel shows one field to paste a key into. See below. | Any provider and model. |
| **Voice** | The best available speech provider for the platform is chosen automatically. See [voice.md](voice.md). | Any provider, microphone, language and clean-up behaviour. |
| **Settings** | No configuration file needs to exist. | Every setting can be changed by asking an agent, with `rvw config`, on the settings page, or in a file. See [configuration.md](configuration.md). |

## The assistant's key

A model has to run somewhere, so the assistant is the one feature that cannot be fully free of
setup. The aim is that most users still do nothing.

The daemon looks for a way to reach a model, in this order:

1. A provider set explicitly in settings, or a key stored during `rvw install`.
2. A provider key in the daemon's environment (for example `ANTHROPIC_API_KEY` or
   `OPENAI_API_KEY`).
3. A local model server on its default port.

The daemon runs as a service, and a service does not see variables that are exported in a shell
profile. So `rvw install`, which you run in your shell, looks there: if it finds a provider key it
asks whether to store it in the system keyring for the assistant.

If nothing is found, the chat panel shows a single field for a key, stored in the system keyring.
The rest of Review Master does not depend on the assistant.

**One click of consent.** Before the first use of a provider you did not choose yourself, the chat
panel asks once whether to use it. This is the one deliberate exception to "no first-run
questions". Sending code to a third party and spending on a key should not happen silently, and a
key found in the environment may be a project's and not yours.

**The path that would need no key.** Someone who uses Review Master almost certainly has a coding
agent installed and logged in. Running the assistant through that client would need nothing from
them. It is not in the default order, because a provider's terms may not allow a third-party tool to
use a subscription login this way. At the time of writing, Anthropic's terms restrict third-party
products from relying on a subscription login without approval. It stays a per-provider question, recorded in
[decisions.md](decisions.md#d10-assistant-runtime), and would be opt-in wherever it is allowed.

## What stays optional on purpose

The attached index and the live language server need a toolchain, because precise type-aware
analysis needs one. They are extras for people who want them. Nothing in the normal review flow
depends on either, and the UI never asks for them.

## Keeping it true

- The test for every milestone is run on a clean machine image with no toolchains installed.
- A change that adds a required setting, a required install or a first-run question is treated as a
  regression.
- The built-in parser tier is measured per language (see
  [code-intelligence.md](code-intelligence.md#measuring-it)), because "works out of the box" only
  counts if what works is good enough to rely on.
