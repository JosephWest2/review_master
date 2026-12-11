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
    i3 --> u1["An agent calls submit_review with a repository path"]
    u1 --> u2["The MCP shim starts the daemon if it is not running"]
    u2 --> u3["The repository is registered automatically"]
    u3 --> u4["Languages are detected per file<br/>grammars are built in"]
    u4 --> u5["The agent posts a link"]
    u5 --> u6["You open it: diff, highlighting, go-to-definition all work"]
```

`rvw install` is the only setup command, and it is a convenience: it finds the agent clients on the
machine and adds the MCP server to each. Adding the server by hand is one line in a client's
configuration.

## Where setup could creep in

| Area | Default, with no setup | Optional |
| --- | --- | --- |
| **Languages** | Every file's language is detected from its name, extension and first line. Grammars and queries for all supported languages are compiled into the binary. | `.gitattributes` overrides are honoured. |
| **Navigation** | Go-to-definition, go-to-implementation, find-references and outlines come from the built-in parser tier for every supported language. No toolchain is used. | An attached index or a language server for more precision. See [code-intelligence.md](code-intelligence.md#go-to-definition-in-tiers). |
| **Repositories** | A repository is registered the first time an agent submits a review for it. | Restrict the daemon to listed directories. |
| **The daemon** | Started on demand by the MCP shim or by `rvw open`. A fixed default port, with a fallback if it is taken. | Run it as a login service. Change the port. |
| **Credentials between agent and daemon** | A token is generated on first run and read by the shim. You never see it. | |
| **Priority rubric and gate** | Built-in defaults. | Per-repository overrides under `.review-master/`. |
| **Appearance and keys** | A light and a dark theme following the system setting. One default keymap. | Themes, rebinding, a non-vim keymap. |
| **Assistant** | Uses credentials it can find by itself. If it finds none, the chat panel shows one field to paste a key into. See below. | Any provider and model. |
| **Voice** | The best available speech provider for the platform is chosen automatically. See [voice.md](voice.md). | Any provider, microphone, language and clean-up behaviour. |
| **Settings** | No configuration file needs to exist. Settings are changed in the UI. | A configuration file, for those who keep theirs in version control. |

## The assistant's key

A model has to run somewhere, so the assistant is the one feature that cannot be fully free of
setup. The aim is that most users still do nothing.

The daemon looks for a way to reach a model, in this order:

1. A provider set explicitly in settings.
2. A provider key already in the environment (for example `ANTHROPIC_API_KEY` or `OPENAI_API_KEY`).
3. A coding agent's command-line client that is installed and logged in on this machine. The
   assistant runs through it, with only Review Master's read-only tools enabled.
4. A local model server on its default port.

Someone who uses Review Master almost certainly has a coding agent installed, so step 3 is the
common case and needs nothing from them. If nothing is found, the chat panel shows a single field
for a key, stored in the system keyring. The rest of Review Master does not depend on the assistant.

Step 3 has to be confirmed for each client: that it can be run with its own tools switched off, and
that using it this way is within its terms. See [decisions.md](decisions.md#d10-assistant-runtime).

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
