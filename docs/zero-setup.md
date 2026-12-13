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
    i2 --> i3["Detected agent clients get the MCP server added"]
    i3 --> i4["Start the daemon on demand<br/>open the UI once to pair the browser"]
    i4 --> u1["An agent calls submit_review with a repository path"]
    u1 --> u2["The daemon starts if it is not running"]
    u2 --> u3["The repository is registered automatically"]
    u3 --> u4["Languages are detected per file<br/>grammars are built in"]
    u4 --> u5["The agent posts a link"]
    u5 --> u6["You open it: diff, highlighting, go-to-definition all work"]
```

### Installation and browser pairing (proposed)

`rvw install --dry-run` shows the proposed entries and browser action without writing,
starting the daemon or launching a browser. `rvw install` applies the plan and runs
`rvw open --browser`. To install by hand, register the absolute executable as a stdio server
with the argument `mcp`, then run `rvw open --browser`.

| Client | User file and override | Entry |
| --- | --- | --- |
| [Claude Code](https://code.claude.com/docs/en/mcp#user-scope) | `.claude.json` in the home directory or in [`CLAUDE_CONFIG_DIR`](https://code.claude.com/docs/en/env-vars) when set | `mcpServers.review_master` with `type: stdio` |
| [Codex](https://developers.openai.com/codex/mcp/) | `config.toml` in `CODEX_HOME` (default `.codex` under home) | `mcp_servers.review_master` |
| [Antigravity CLI](https://antigravity.google/docs/mcp/) | `.gemini/config/mcp_config.json` under home | `mcpServers.review_master` |
| [Gemini CLI](https://geminicli.com/docs/reference/configuration/) | `.gemini/settings.json` under `GEMINI_CLI_HOME` (default home) | `mcpServers.review_master` |

The installer looks for the client directories, including `.claude`, or Claude's user
file. Antigravity uses the `.gemini/config` directory. The older Gemini CLI must also
have a `gemini` executable on PATH for installation, since both clients use `.gemini`.
If Gemini CLI is no longer on PATH, reinstalling removes its old entry only if it
still matches the receipt. The installer reports removals and says when it finds no clients.
For Claude Code the installer edits just the user entry and reads it back to verify
the command, arguments and environment at that moment. Restart Claude Code if it is
running. It may rewrite the file. If the entry disappears or verification fails,
quit the client and rerun `rvw install`.
All entries specify the absolute command, arguments and the non-secret `HOME`,
`XDG_DATA_HOME` and `RVW_PORT` in `env`. Git still needs to be on the client's path.
Codex offers explicit forwarding through `env_vars`, [Gemini filters inherited
variables](https://geminicli.com/docs/tools/mcp-server/) and Claude Code supports
explicit `--env` values. No client needs to forward `RVW_SESSION`. Supply a stable
`caller` argument when the client doesn't pass it.

TOML comments and unrelated bytes stay in place. JSON may start with a UTF-8 byte-order
mark. Comments in JSON stop the plan with an error. The installer skips linked and
special files, validates all edits first and stages them beside the originals. Each
replacement is atomic. A later write failure triggers rollback, leaving concurrent
user edits alone. A crash can interrupt a multi-file update. A private `installed.json`
receipt identifies managed entries and newly created files. Repeat installation repairs
a moved command. `rvw uninstall [--dry-run]` removes managed entries, preserving custom
servers, review data and browser sessions.

**Browser access and threat model (proposed).** When opening a browser, `rvw open [review]` asks the private
control socket for a single-use ticket. The daemon writes a mode `0600` HTML file in
the mode `0700` data directory. Only its path reaches `xdg-open` or `open`. It navigates
to the public pairing page with the ticket in a fragment. The client immediately clears
the fragment from the address bar and posts the ticket in the body. Browser history
can retain the original `/pair#…` entry in Chrome and Firefox. After pairing, its ticket
is already spent. Redemption or expiry (60 seconds by default) removes the file.
A new manual pairing replaces the previous manual file. Each agent-opened viewer
has its own file so the browser can open them in any order, even while you pair
manually. A failed viewer launch removes only its unused file. The next start
cleans up after a crash.

The desktop may accept the request without opening a window. Open the printed file
in your browser by hand if needed. A Snap or Flatpak browser may be unable to read
the file. Use a browser with access to the data directory, keeping the file private.
If launching fails after installation, the client changes remain in place. Run
`rvw open --browser` to try again or get a fresh file.
Review links contain only ids. The [viewer API](viewer-api.md) uses the paired session.

A page on another origin cannot use the API or read reviews. The daemon checks Host,
Origin and fetch site. Across sites the public pairing page requires a top-level navigation. Review and item
links also require a user click for a cross-site navigation. Pairing and owner POSTs require the exact origin. Each pairing returns
a fresh random credential, kept in origin-scoped local storage and sent only in
`X-Rvw-Browser` on same-origin owner requests. Cookies would reach every loopback
port. The server stores only a hash of the secret. A session expires after 30 days
without authenticated use. `rvw sessions` lists active ids, pairing times, last use
and expiry in Unix milliseconds. Use `rvw sessions revoke 3` or `rvw sessions revoke all`
to invalidate one or all. Revoking all also cancels any unused ticket. Pair the browser again with
`rvw open --browser`. Use `rvw sessions --history` for past sessions and the review and revision
ids of their delivered responses. End times for sessions removed before auditing
was added are unknown.

Other unprivileged users cannot access the store, agent token or private socket.
No credential is passed in process arguments, child environments, request lines or
logs. While the daemon is down another user could take the port and serve a page on
the same origin. The daemon reports an occupied port and refuses to start.
As with [D4's hooks](decisions.md#d4-enforcing-a-blocking-review), a process running
as you, including an agent with a shell and any code it runs, can act as you by using
the socket or changing the store. Separate entry points prevent accidental approvals.
The event log records when each browser paired and which session made each response.

### Desktop window

Starting the app runs its bundled `rvw` to find or start the daemon. The daemon reports
its bound origin and sends a one-use ticket on a private control connection. The shell
keeps the connection open for navigation requests and closes when the daemon exits.
Closing the window leaves the daemon running.

The shell keeps its own Chromium profile under the private data directory. An isolated
preload checks for a valid session on a same-origin page before loading the client. On a
fresh start without a valid session it redeems the ticket in a POST body. Its deadline
is the same as a browser ticket's. The two can be outstanding independently. No ticket
enters the shell's URLs. The session uses the same origin storage, idle expiry and
`rvw sessions` controls as a browser. Revocation takes effect on the next authenticated
request. Restart the app to pair again.

A second launch raises the existing window. With the app running, `rvw open [review]`
and `rvw .` send the destination there. Use `rvw open --browser` to pair a browser
even while the window is open. A review or item link in a paired browser asks the daemon
to open it in the window. The tab reports success once the window acknowledges. A
browser without a session, or without a running window, loads the usual web client.
Opening a link grants no access.

The window accepts only the daemon origin. HTTP and HTTPS links to other origins open
in the system browser. The main frame at the daemon origin can write sanitized content
to the clipboard for selection copy. The window denies clipboard reads, other permission
requests, other schemes, downloads and new windows.
The client runs sandboxed with context isolation, no Node integration and no exposed
desktop APIs.

### The daemon's lifecycle

The MVP starts the daemon directly. Bare `rvw` and commands that need the daemon start it
detached and wait until it is listening. `rvw serve` runs it in the foreground. Help and version
run locally even when startup would fail. `rvw stop` shuts down either kind and succeeds if
nothing is running. SIGINT and SIGTERM also request an orderly shutdown.
When shutdown starts, the daemon interrupts open viewer event polls and agent
feedback waits with HTTP 503 so they leave time for writes to finish and SQLite
to close. On restart, resume a wait from the last cursor you received.

A startup lock serialises concurrent commands. A private Unix socket carries the daemon's
semantic version, executable hash, listening port and shutdown requests. CLI and
MCP requests use HTTP over this same socket with the usual token and request checks.
The daemon tries to raise its open-file limit and needs at least 80. It sets aside
32 descriptors for local work, 16 for control connections (including the window), four for queued commands
and by default 12 for short private requests. It budgets ten descriptors per concurrent
Git child, allowing one child per 20 remaining descriptors, with a minimum of one and
a maximum of 32. Half of what remains (rounded down, capped at 512 by default) is for
loopback connections. Excess loopback connections close immediately. The rest allows up
to 4,096 held private waits by default. At capacity a private wait still checks for events.
The CLI and shim honour the retry delay on an empty poll. Short requests can still queue
behind other commands or Git work. The reserve separates them from held waits.

Public connections get five seconds and a 64 KiB buffer for headers. This leaves room
for cookies from other loopback ports. Private requests keep a 16 KiB buffer.
Private connections serve one request and get 500 ms each for headers and body by default.
While a public write is blocked, the daemon checks every 30 seconds whether the TCP
send queue has shrunk. This leaves time for a browser to consume buffered chunks. A
positive write restarts the clock. A full interval without progress ends the connection.
Private writes keep a five-second deadline. Neither timer runs during a quiet event stream.

A newer command replaces an older daemon. At the same version only a changed executable
triggers replacement. Before stopping the old daemon the launcher checks whether it can
bind a different requested port. A command reuses a matching or newer daemon at the port
reported on the private socket. An explicit `rvw serve` reports that it is already running.

The default address is `http://127.0.0.1:4810`. The client is at `/` and `GET /health` returns
`ok`. An explicit `server.port` takes precedence over `RVW_PORT` at the next start.
If the port is occupied, the command reports the conflict. Use `rvw config set server.port=0`
to recover on an available port.
Tests explicitly request port zero to let the OS choose a free port. Each user has a private
`review-master` directory under XDG data home on Linux or Application Support on macOS. It
holds the lock, socket and a random 32-byte agent token stored as hex with mode `0600`.
Browser session hashes and review state live in
`reviews.sqlite` and immutable snapshot objects under `objects` *(proposed)*.
The detached daemon writes stderr to `daemon.log`, starting over when it reaches 1 MiB.

**The review store.** The daemon has one SQLite writer. After checking the schema and
committing any upgrade, it tries write-ahead logging (WAL) on local disk. This makes
frequent commits such as recording browser activity cheaper. Before switching, the
daemon tests a WAL commit and checkpoint in a temporary directory beside the store.
The store keeps its existing journal if this test fails, if SQLite declines the
switch or if the companion filenames are taken. Both modes use full synchronization.
Each request still waits for its commit.

**Backing up or moving the store.** Run `rvw stop` first and keep the daemon stopped
while copying the private data directory. SQLite normally merges the log into
`reviews.sqlite` and removes `reviews.sqlite-wal` and `reviews.sqlite-shm` when the
last connection closes. After an interruption the log can hold committed changes
that are missing from the main file. Keep any companion files together with the
database under their original names so SQLite can recover on the next start.
If the new filesystem cannot map the WAL index into shared memory, SQLite needs
exclusive access to recover the store. If the settings file is invalid, the launcher
also needs exclusive access to read the last saved port, including changes still
in the log. It leaves the log in place. The daemon checks the schema and applies
any upgrade under that lock, then SQLite merges the log into the database and
switches to a rollback journal. If another reader keeps the lock from being
acquired, close that reader and start the daemon again.

**Later, with a service manager.** A daemon that the MCP shim simply spawned would inherit the agent's environment and sandbox, and
might be killed when the agent's session ends. So the daemon is a per-user service (a systemd user
unit, a launchd agent) with socket activation: the system starts it on the first connection, in the
user's own environment. If no service manager is available, the shim starts it detached, under a
lock so that two shims cannot start two daemons. The shim and the daemon exchange versions when they
connect, and a shim that is newer than the running daemon restarts it.

## Where setup could creep in

| Area | Default, with no setup | Optional |
| --- | --- | --- |
| **Languages** | Every file's language is detected from its name, extension and first line. Grammars and queries for all supported languages are compiled into the binary. | `.gitattributes` overrides are honoured. |
| **Navigation** | Go-to-definition, go-to-implementation, find-references and outlines come from the built-in parser tier for every language at the Navigate level or above ([the list](code-intelligence.md#languages)). The rest are highlighted. No toolchain is used. | More precision from a precise index. One that already exists in the project is used automatically. Where a language tool and a built project are already on the machine, building one is offered in one click. See [code-intelligence.md](code-intelligence.md#using-what-is-already-there). |
| **Repositories** | Naming a subdirectory registers the working tree root. Linked worktrees have separate review scopes. | Restrict the daemon to listed directories. |
| **The daemon** | The MVP starts it on demand at a fixed default port and reports conflicts to keep links stable. Service registration with `rvw install` comes later. | Change the port. Run it by hand. |
| **Credentials between agent and daemon** | A token is generated on first run and read by the shim. You never see it. | |
| **The browser** | `rvw install` opens the UI once, which pairs the browser with the daemon. Links work from then on. | |
| **Exploring** | `rvw .` opens the current directory, the way `code .` does, with nothing prepared and no agent involved. It works on any directory, in a git repository or not. | |
| **Uncommitted work** | An agent can submit a dirty working tree. Nothing has to be committed first. | |
| **Knowing something arrived** | A desktop notification for blocking reviews and questions. | Notification rules. |
| **Reading-list guidance, response options and review policy** | Built-in defaults. | Per-repository overrides under `.review-master/`. |
| **Appearance and keys** | A light and a dark theme following the system setting. Nothing to learn before starting: pointing and scrolling work as on a web page, and `?` lists the keys. | Themes. Rebinding any key. |
| **Assistant** | Off until you connect it, which is one click: the chat panel lists the ways available on this machine and you pick one. It does not start using a key or a login by itself. See below. | Any provider and model. |
| **Voice** | The best available speech provider for the platform is chosen automatically. See [voice.md](voice.md). | Any provider, microphone, language and clean-up behaviour. |
| **Settings** | No configuration file needs to exist. | Every setting can be changed by asking an agent, with `rvw config`, on the settings page, or in a file. See [configuration.md](configuration.md). |

## Connecting the assistant

A model has to run somewhere, so the assistant is the one feature that needs a step. The step is
one click.

The first time you open the chat panel, it shows the ways to connect that are available on this
machine, and you pick one:

| Choice | Offered when | What it uses |
| --- | --- | --- |
| **A coding agent you already use** (Claude Code, Codex, Antigravity) | Its command is installed | That agent's own command-line client, run by Review Master. It uses the login and the subscription you already have with it. No key. |
| **The key in your environment** | `ANTHROPIC_API_KEY` or `OPENAI_API_KEY` is set | That key, with the provider's API directly |
| **A local model** | A local model server answers on its default port | That server. Nothing leaves the machine when the model itself runs there. Some local servers can also pass requests to hosted models, so the panel shows which model is in use. |
| **Paste a key** | Always | A key you enter, kept in the system keyring |

Until a connection is set up, the assistant is off. Review Master does not fill one in for you
and start using it in the background, even when a key or an installed agent is right there.
That is the whole rule. There is no confirmation dialog and nothing to agree to: picking an
option is the setup.

The connection is a setting like any other, so it can also be set from the command line or by an
agent ([configuration.md](configuration.md#who-may-change-what)).

**How the planned list is built.** Three quick checks: whether the two environment variables are set
(only that they exist; a value is read when you pick that option), whether the agent commands
are on the `PATH`, and whether a local model server answers on its default port. It does not go
looking anywhere else for keys.

**Keys from the shell (planned).** The daemon runs as a service and usually does not see variables
exported in a shell profile. The `rvw` command does, because you run it in your shell. So when
`rvw` opens a window it tells the daemon which of the two names are set, without their values,
and the option appears in the list. If you pick it and the daemon cannot see the variable
itself, the panel shows the one command that hands the key over from your shell:
`rvw assistant connect --from-env ANTHROPIC_API_KEY`. `rvw install` asks nothing about keys and
copies nothing.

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
