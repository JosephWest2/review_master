# Security

The daemon reads source code, takes input from agents and may hold a model key. Every HTTP route sits
behind the shared loopback checks, and a GET never changes state.

## Web pages and other origins

- A page from any other origin, another loopback port included, cannot read reviews or drive the daemon.
  It listens on loopback only and checks the host, origin and fetch site of every request. Owner routes
  take only their own origin. Pages, static files and links hold no secret.
- Agents and browsers have separate credentials. An agent uses a bearer token from a private file. A
  browser has a paired session, which a person can list and revoke, which ends after `browser.idle_days`,
  and of which the store keeps only a hash. It travels in a header and never in a cookie, because cookies
  reach every loopback port.

## Other users on the machine

- They cannot reach the store, the agent token or the control socket: the data directory is private.
- No secret appears in process arguments, child environments, request lines or logs.
- **Known gap:** while the daemon is down, another user could bind its port and serve a page that shares
  the origin's browser storage. The daemon refuses to start on an occupied port and says so.

## Processes running as you: no boundary

An agent with a shell can read and change the store and act as you through the control socket, even
approve its own review. The separation only prevents mistakes, as the blocking hooks do
([D4](decisions/reviews.md#d4-enforcing-a-blocking-review)). Enforcement would need a boundary outside
the machine. Instead, an answer keeps the session of the agent that gave it. `rvw sessions --history`
lists only the answers given in a browser.

## Repository content is untrusted

- The parser reads files and never runs them. Every Git call (`crates/git/src/command.rs`) is hardened to
  run no program that the repository's configuration names. A missing object is never fetched.
- Git's own error text is never passed on, because it can quote any file you can read.
- Only refs under `refs/review-master/` are written to a repository.
- A repository's `.review-master/config.toml` cannot set anything that runs a tool, allows index builds,
  names a provider or an address, touches keys or holds standing instructions. In policy the stricter
  value wins.
- A repository's guidance reaches agents only in a part of `get_guidelines` marked as from the
  repository, never in server instructions, tool descriptions or command help. Telling an agent about an
  index runs nothing.
- Only a paired browser can ask to open a file in the system opener or your `editor.command`. The daemon
  checks at launch that it is a regular file beneath the working directory, and passes arguments without
  a shell.
- Viewer paths are keys into saved snapshots, never paths read from disk. Symlinks are never followed.
- Not built: an index found inside a snapshot would be repository content, to be checked against the
  files, labelled as from the repository, and listed beside the parser's answer where they differ.

### Index builds

- A build runs the repository's build scripts, macros, plugins and source generators as you, with your
  network and any file you can read. It runs only when an agent or the person asks, or by itself after
  the person's yes (`index.build`). A yes covers whatever is at that path later, such as another person's
  branch.
- The private copy that Java and C# builds use keeps build output apart and confines nothing.
- The repository's files decide only which of its own directories are built, never a command or a path
  outside it. A `.venv` in it is only read, and its Python runs only if you activated it. **Known gap:**
  a link there can bring the version number of a package from outside the repository into the index.
- An index keeps the paths, versions and flags it was built with, but never a proxy, a module server or
  the options for Java, Maven and Gradle, which can hold a password. Of an address in the output of a C#
  build only the host is kept. Every `dotnet` runs with telemetry off.
- Without a caller's variables Go asks no server, because a request could name a private module. **Known
  gap:** Maven, Gradle and NuGet do ask, with the settings in your home directory and the repository.
- Cancelling, shutdown and the limits on time and memory cover the indexer's session, and in a Java or C#
  build every child. **Known gaps:** elsewhere a child with a session of its own can go on running, and
  in those two one whose parent ended within the last second. Where memory cannot be measured, only the
  time is limited, and the build says so.
- **Known gap:** a program that already runs as you could replace the directory with a link between the
  check and the start of a process there.
- An indexer is checked against its pinned SHA-256 before it is unpacked, within a size limit and only
  plain files inside the installation, and against the recorded hash before each use.

## The window

- Repository strings are drawn as text, never as HTML. Text from agents and rendered Markdown have no
  HTML and no remote images, and opening a document requests nothing.
- A link opens only when you click it or press `Enter` on it, a web link in a new tab of your browser that
  cannot reach the app's nor knows where you came from. The address shown is the one that opens, with letters
  outside ASCII encoded. A link with a user name, or to anything but the snapshot, `http` or `https`, is
  text.
- The client runs under a content security policy that allows no remote resources, also for your own CSS,
  which only your global settings can hold. Diagrams are drawn in a sandboxed frame without network, and
  their links do nothing.
- The desktop window loads only the daemon's origin and makes no connection of its own to another
  machine. The page has no Node integration or desktop APIs, may only write to the clipboard, and cannot
  download, open windows or press the window's buttons.

## Agents and settings

- Any agent with the token can see what you have open and show things in your window, with its name
  ([D20](decisions/assistant.md#d20-the-viewers-tools-are-open-to-any-agent)).
- A push shares the selection, its place and your question at once with every agent that listens there,
  also code that is not committed. Later listeners can read it. A claim says who answers, not who can
  read. Held comments stay private.
- Any caller can change any setting without confirmation. The defence is that it shows: a notice with an
  undo, the change log, and a review that keeps the policy and rubric it was submitted under
  ([D12](decisions/principles.md#d12-settings)).
- Provider keys are write-only and live in the system keyring, with no plaintext fallback and no import
  from the environment. A key is sent only to the address it was entered for, and changing that removes
  it.

Rules for the assistant and voice, which are not built, are in [planned.md](planned.md).
