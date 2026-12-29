# Security

The daemon reads source code, takes input from agents and may hold a model key. Every HTTP route
sits behind the shared loopback checks, and a GET never changes state
([AGENTS.md](../AGENTS.md#development)).

## Web pages and other origins

- A page from any other origin, including another loopback port, cannot read reviews or drive
  the daemon. The daemon listens on loopback only and checks the host, origin and fetch site of
  every request. Owner routes accept only an exact same-origin request, and the shell page,
  static files and links hold no secret.
- The browser credential travels in a header, never a cookie: cookies reach every loopback port.
- Agents and browsers have separate credentials. Agents use a bearer token from a private file.
  Each browser has its own paired session, which a person can list and revoke and which ends
  after `browser.idle_days` (30 by default); the store keeps only a hash of it.

## Other users on the machine

- Other unprivileged users cannot reach the store, the agent token or the control socket: the
  data directory and its files are private to you.
- No secret appears in process arguments, child environments, HTTP request lines or logs.
- Known limit: while the daemon is down, another user could bind its port and serve a page that
  shares the origin's browser storage. The daemon refuses to start on an occupied port and says so.

## Processes running as you: no boundary

An agent with a shell, or code it runs, can read and alter the store and act as you through the
control socket, even approving its own review. The separation prevents mistakes, as the blocking
hooks do ([D4](decisions/reviews.md#d4-enforcing-a-blocking-review)); independent enforcement
needs a boundary outside the machine.

Attribution is kept instead: an agent recording your choice uses its own session, which the event
log tells apart from a paired browser. `rvw sessions --history` is the audit.

## Repository content is untrusted

- Only a paired browser can ask the daemon to open a file in the system opener or the global
  `editor.command`. It resolves the saved snapshot entry and checks the regular file beneath
  the working directory again at launch. It passes arguments directly, without a shell.
- The parser reads files and never executes them.
- Every Git call is hardened (`crates/git/src/command.rs`) so that it runs no program, because
  Git runs programs a repository's configuration names. A missing object is never fetched, even
  from a promisor remote; the daemon refuses with a message.
- Git's own error text is never passed on. It can quote any file you can read, because a
  repository's configuration can include one.
- The only writes to a repository are pin refs under `refs/review-master/`. A repository opened
  to look at is not yours to change.
- A repository's `.review-master/config.toml` cannot set anything that runs a tool, names a
  provider or an address, or touches keys. Where it sets policy, the stricter value wins. A
  repository you opened is untrusted, and so is its settings file.
- A repository's guidance reaches agents only in a part of `get_guidelines` marked as from the
  repository, never in server instructions, tool descriptions or command help. Those are given
  at connect, before any repository is known, and an agent weighs repository text like a README.
  The navigation guidance returned when a project opens also comes from global settings.
  Reporting it neither downloads an indexer nor runs the project.
- Your standing instructions (`guidance.custom_instructions`) reach agents as your own words, so
  only your global settings can hold them. In a repository's settings the key is refused with a
  warning that leaves out its text.
- An index build runs the repository's build scripts and macros, as building it would. For Java
  that is its Maven or Gradle build, its wrapper script and the plugins they load, for C# its MSBuild
  targets and source generators and what its NuGet packages add to them. It runs
  only when an agent or the person asks for it, or by itself in a repository where the person
  has said yes (`index.build`). That is a setting of the person, and one in the repository's own
  file is refused with a warning. A yes is for a path, as in editors that ask
  whether to trust a folder: it covers whatever is there later, such as another person's branch or
  another repository in the same place. The indexer runs as you, in the repository or, for Java and C#, in a
  private copy of it that keeps build output apart but confines nothing, with
  the daemon's environment plus the caller's `PATH`, toolchain and proxy variables. Its index
  keeps those that are a path, a version or a flag, for later builds. It never keeps a proxy, a module
  server or the options for Java, Maven and Gradle, which can hold a password, only that such options
  were given. Without a caller's variables Go asks no server, because a request could name a private
  module. Maven, Gradle and NuGet do, with the settings in your home directory and the repository.
  Of an address in the output of a C# build only the host is shown and saved, because a NuGet source can
  hold a password in it. Every `dotnet` runs with telemetry off. The indexer can reach
  the network, for dependencies, and any file you can. The repository's files decide only which
  of its own directories are built, never a command or a path outside it. A Python project's
  `.venv` can come with the repository, so it is only read, within a limit. Its Python runs only if
  you activated it. A link there can bring one thing from a file outside the repository into the
  index: the version number of a package whose directory name has none. The daemon checks that
  the directory has not become a link just before it starts each process there. Only a program
  already running as you could replace it in the moment between.
  The daemon runs one build at a time. Cancellation, daemon shutdown, `index.timeout_minutes`
  and the sampled `index.memory_mb` bound cover the indexer's session, with every process it starts
  there. A child that leaves it, such as a compiler cache server starting a separate session, can keep running
  and its memory no longer counts toward the limit. The children of a Java or C# build stay covered, because
  Gradle always starts a daemon that way. .NET build servers are turned off.
  Children are found by their parent once a second, so only one
  whose parent exited within that second escapes. If memory cannot be measured, the build
  reports that only the time limit is enforced.
- The installer identifies each part of a release by its version, URL and pinned checksums. It checks the
  download against its pinned SHA-256 before unpacking and checks the installed program
  and script packages against their recorded hash before reuse. It bounds expanded size
  before extraction. Only plain files and directories inside the installation are extracted.
- Not built yet: a language server, and indexes found inside a snapshot. A found index is
  repository content: checked against the files at both ends of an answer, labelled as from the
  repository, and listed beside the parser's answer where they differ through an import.

## The window

- File contents and every other repository string are drawn as text, never as HTML. Documentation
  cards use only text that arrived with the links or ships with the reader.
- Text from agents (titles, notes, replies, answers, annotations) and rendered repository
  Markdown are restricted: no HTML, no remote images (an image shows its description), and
  opening a document requests nothing, not even the address of a linked site from a name server.
- A link opens only when you click it or press `Enter` on it. In repository Markdown it can open a path of
  the same snapshot. An `http` or `https` link there or in text from agents opens in your browser, in a new
  tab that cannot reach the app's and is not told where you came from. The address beside the link and at the
  pointer is the one that opens, with letters outside ASCII encoded, so that a look-alike name shows.
  Every other link is text, and so is one with a user name, which can pass for another site.
- Mermaid diagrams are drawn in one sandboxed frame with no network access, and diagram links
  are inert.
- The client runs under a content security policy that allows no remote resources. It also covers
  your own stylesheet, which only your global settings can hold.
- Viewer paths are exact keys into saved snapshots, never paths read from disk. Symlinks are
  listed but never opened or followed, and a viewer read never captures a new snapshot.
- The desktop window makes no connection of its own to another machine, not even for a spelling
  dictionary, so it checks spelling only on macOS, which needs no download.
- The desktop window loads only the daemon's origin; other web links open in the system
  browser. The shell draws the window buttons itself, and page code cannot press them.
  It gives the page no more than a browser tab: no Node integration or desktop APIs,
  and permission requests other than the page's own clipboard writes, clipboard reads, downloads
  and new windows are denied.

## Agents and settings

- A push immediately shares the selection, path, range, saved commit or content ID and
  optional question with any agent holding the token that watches the review or, for
  standalone exploration, the repository. This can include uncommitted code, even in
  a directory without Git. Later listeners can read the thread. A claim coordinates
  who answers. It does not restrict who can read. Other held comments stay private.
- Any agent holding the agents' token can see what you have open and show things in your window.
  That is what the tools are for, and such an agent already runs as you. What it shows names its
  source ([D20](decisions/assistant.md#d20-the-viewers-tools-are-open-to-any-agent)).
- Any caller can change any setting without confirmation. The defence is visibility: a notice
  naming who changed it with an undo, the change log, and a review keeping the policy and rubric
  it was submitted under ([D12](decisions/principles.md#d12-settings)).
- Provider keys are write-only: nothing returns one. A key is bound to the address it was
  entered for and sent nowhere else, and changing the address detaches it. Keys live in the
  system keyring, with no plaintext fallback and no import from the environment.

Rules for the unbuilt assistant and voice are in [planned.md](planned.md).
