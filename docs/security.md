# Security

The daemon reads source code, takes input from agents and may hold a model key. Below: who can
reach it, what is untrusted, where there is no boundary, and why. Every HTTP route sits behind the
shared loopback checks, and a GET never changes state ([AGENTS.md](../AGENTS.md#development)).

## Web pages and other origins

- A page from any other origin, including another loopback port, cannot read reviews or drive
  the daemon. The daemon listens on loopback only and checks the host, origin and fetch site of
  every request. Owner routes accept only an exact same-origin request, and the shell page,
  static files and links hold no secret.
- The browser credential travels in a header, never a cookie: cookies reach every loopback port.
- Agents and browsers have separate credentials. Agents use a bearer token from a private file.
  Each browser has its own paired session, which a person can list and revoke and which ends
  after 30 idle days; the store keeps only a hash of it.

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

- The parser reads files and never executes them.
- Every Git call is hardened, not only a fallback: no hooks, filters, external diff or text
  conversion, pager, prompts, filesystem monitor, replacement objects, optional locks or
  transports, with a clean environment and no system or global configuration that could name a
  program, because Git runs programs a repository's configuration names. A missing object is
  never fetched, even from a promisor remote; the daemon refuses with a message.
- The only writes to a repository are pin refs under `refs/review-master/`. A repository opened
  to look at is not yours to change.
- Snapshot limits do not recognise a secret. A small untracked, unignored file such as a stray
  credentials file goes into a working-tree submission, so the result lists the untracked files
  that went in and the review shows them.
- A repository's `.review-master/config.toml` cannot set anything that runs a tool, names a
  provider or an address, or touches keys. Where it sets policy, the stricter value wins. A
  repository you opened is untrusted, and so is its settings file.
- A repository's guidance reaches agents only in a part of `get_guidelines` marked as from the
  repository, never in server instructions, tool descriptions or command help. Those are given
  at connect, before any repository is known, and an agent weighs repository text like a README.
- Not built yet: anything that runs a repository's code (a precise index build, a language
  server) is off until turned on for that repository, since it runs the change's build scripts
  and macros. An index found inside a snapshot is repository content: checked against the files
  at both ends of an answer, labelled as from the repository, and listed beside the parser's
  answer where they differ through an import.

## The window

- File contents and every other repository string are drawn as text, never as HTML. Documentation
  cards use only text that arrived with the links or ships with the reader.
- Text from agents (titles, notes, replies, answers, annotations) and rendered repository
  Markdown are restricted: no HTML, no remote images (an image shows its description), links
  show their destination as inert text, and opening a document requests nothing.
- Mermaid diagrams are drawn in one sandboxed frame with no network access. Only pixels,
  dimensions and an accessible description come back, and diagram links are inert.
- The client runs under a content security policy that allows no remote resources.
- Viewer paths are exact keys into saved snapshots, never paths read from disk. Symlinks are
  listed but never opened or followed, and a viewer read never captures a new snapshot.
- The desktop window loads only the daemon's origin; other web links open in the system
  browser. It gives the page no more than a browser tab: no Node integration or desktop APIs,
  and permission requests, clipboard reads, downloads and new windows are denied.

## Agents and settings

- Any agent holding the agents' token can see what you have open and show things in your window.
  That is what the tools are for, and such an agent already runs as you. What it shows names its
  source and is rendered as restricted text
  ([D20](decisions/assistant.md#d20-the-viewers-tools-are-open-to-any-agent)).
- Any caller can change any setting without confirmation. The defence is visibility: a notice
  naming who changed it with an undo, the change log, and a review keeping the policy and rubric
  it was submitted under ([D12](decisions/principles.md#d12-settings)).
- Provider keys are write-only. No path returns one: not the settings tools, `rvw config get`,
  the change log or the web client. A key is bound to the address it was entered for and sent
  nowhere else, and changing the address detaches it. Keys live in the system keyring, with no
  plaintext fallback and no import from the environment.

Rules for the unbuilt assistant and voice are in [planned.md](planned.md); the assistant is off
until you set up a connection ([D12](decisions/principles.md#d12-settings)).
