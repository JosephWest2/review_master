# Decisions: platform

## D1: Application shell

**Decision.** Electron, as a thin window around the web client the daemon serves. The same client
also opens in a paired browser on the same machine. A command or an agent that opens a page starts
the app. A browser is used only when a person asks for it, once or with a setting.

**Status.** Accepted 2026-12-12; the shell's details (pairing, link handoff, installation) are
proposed.

**Reason.** From the owner's daily use: an app-mode browser window closes with the browser, is
hard to find in the window switcher and cannot be brought forward, so links from a chat open new
tabs. A browser that opened by itself when the app was closed did the same, and an agent then said
that something was on screen that nobody saw. The tool has one window and a launcher, not tabs.
Electron's costs (download size, memory, packaging) fall on the project, not on the person
installing it.

**What would change it.** The client inside Electron missing the scroll, open or cold-link
[budgets](../budgets.md). The native option would then be reconsidered.

**Alternatives.** A browser tab or app-mode window, for the reasons above. Tauri: it uses the
system webview, and on Linux WebKitGTK is slower and inconsistent. A native Rust GUI: the viewer,
selection, comments and accessibility would all be built by hand.

## D2: Code viewer

**Decision.** A custom, virtualized, read-only renderer over rows from the daemon. The framework
is SolidJS.

**Status.** Accepted 2026-12-12.

**Reason.** There is no text cursor (D15), the code stays solid with boxes over it (D24), tokens
and rows come from the daemon in pages, and unified and split view share one row model. An editor
core wants the whole document in the client and brings a cursor model that is not used. SolidJS
is the lowest-stakes choice, because the viewer does not depend on it.

**What would change it.** The renderer missing the scroll and pointer [budgets](../budgets.md)
with everything in [the renderer requirements](../requirements.md#the-code-renderer) built. The
fallback is read-only CodeMirror 6 with removed lines interleaved as text.

**Alternatives.** CodeMirror 6: two-side line numbers and split view would be built on top, and it
is more than is needed. An existing diff component: it highlights with its own engine, so the
daemon's tokens are not what is drawn. Monaco: large and built for editing.

## D5: One Rust daemon

**Decision.** One long-running Rust process per user holds all state and serves the HTTP API and
the web client. The command line and the MCP stdio server are the same binary, talking to it.

**Status.** Accepted as built.

**Reason.** Several agents and windows share the same reviews, caches and events, and one owner of
the database and caches avoids coordination. Rust because parsing, diffing and indexing are hot
paths, tree-sitter is native to it, and one binary is easy to install.

**What would change it.** Nothing foreseen.

**Alternatives.** Node or Bun with native addons: the hot paths sit behind a foreign-function
boundary, and a runtime has to be installed.

## D6: Feedback delivery

**Decision.** An append-only event log that agents long-poll with a cursor, through
`wait_for_feedback` or `rvw wait`. Agents are advised to run long waits as `rvw wait` in the
background ([agents.md](../agents.md#rules-across-tools)).

**Status.** Accepted as built. What a background `rvw wait` costs is still to measure. A callback
URL for orchestrators is not built.

**Reason.** An agent acts only when a tool call returns, and clients handle server-initiated MCP
messages unevenly. A call that waits is the one mechanism every client supports, and for the agent
it behaves like push.

**What would change it.** Measured tokens per hour of waiting (each timeout costs a model turn)
and time to deliver feedback, per client and transport, for the background `rvw wait` and for the
MCP tasks extension. The tasks extension could then become the default for long waits.

**Alternatives.** Push through server-initiated messages: uneven client support. The MCP tasks
extension, where clients support it: still to measure.

## D7: Where highlighting happens

**Decision.** In the daemon, with tree-sitter, reusing the parse navigation needs. Tokens are sent
to the client. Markdown is parsed in the daemon and drawn by the client. Mermaid diagrams are laid
out by the client, in a sandboxed frame, when they come into view. Two formats are coloured
by small lexers in the daemon instead of a grammar. The only grammar covering the SQL dialects added
13.4 MB to the binary and still lost colour on whole triggers and batches. The FreeMarker grammar
had parse errors on 5 to 26% of the text of real templates.

A language with neither is coloured from the syntax definitions editors use (syntect with
Oniguruma), after the first paint. They run in a process of their own with a time limit, because an
odd line can keep one busy for minutes and nothing else can stop it.

**Status.** Accepted as built. The syntax definitions: owner decision, 2026-12-21.

**Reason.** One parser, one set of grammars and one cache, and a smaller client. Native parsing is
faster, and the result is reused across reviews. Diagram layout stays out of the daemon and out of
startup. A grammar for each of Ruby, Kotlin, Swift and Scala would add 2.1 to 4.7 MB, and all the
syntax definitions together add 1.6 MB.

**What would change it.** Nothing foreseen.

**Alternatives.** Highlighting in the client with TextMate grammars, as Shiki does: often nicer
out of the box, but a second parser and a larger client. For the syntax definitions, a regular
expression engine in Rust: up to four times slower and larger. The ready-made collection as it is:
it includes definitions without a licence.

## D9: Reading repositories

**Decision.** Git does revisions, merge bases, objects, the index, attributes, ignore rules and
the pin refs. The daemon reads working-tree files itself. The gitoxide crates (`gix-hash`,
`gix-object`, `gix-imara-diff`) decode, hash and diff. Every Git call runs hardened
([security.md](../security.md#repository-content-is-untrusted)).

**Status.** Accepted as built, 2026-12-17.

**Reason.** Git is complete and correct for every repository format. One batched process avoids a
process per read, and a stalled read can be stopped, even during pack decompression. Reading the
working tree through Git could run a configured clean filter, so the daemon opens those files
itself, without following symlinks. It works out Git LFS pointers and `ident` without the filter.

**What would change it.** Nothing foreseen.

**Alternatives.** gitoxide for all reads, with Git as the fallback: incomplete for reftable,
partial clones and SHA-256 when compared. libgit2: a C dependency whose repository handle is hard
to share across threads.

## D45: The lists and the code lie on a background

**Decision.** The reading list, the files and each code pane are rounded cards of the page's colour. The
gaps between them are their handles. The background is a tenth of the text's colour on the page's, so
that every scheme and a person's own page colour have one. A glow lies on it, with one setting for both
schemes. A colour set for the panel paints the lists, no longer the top and the status bar, which have
settings of their own. A page colour too close to the text's is only behind the code.

**Status.** The look is from the owner 2026-12-31
([#1248](https://github.com/JosephWest2/review_master/issues/1248)). The rest is built and proposed.

**What a change must keep.** What is painted is smaller than what takes the click, so a rounded button
still fills its bar and the corner of the window. The code stays where it is when a second pane opens,
so the bar above it belongs to the card of the main pane. Text and icons on the background are neutral,
so that they go with any colour, and only a warning is amber. What can be clicked in the middle of a
bar has a fill, since its colour does not say so. They have a contrast of at least 4.5 over
any glow, whose lightness is limited for that. A narrow window has no gap at its sides, because the code needs the room.

**Alternatives.** A bar on a card of its own: it moved the code by the gap. A colour setting for the
background: `--ground` in a person's CSS does it. `clip-path` for the fills: it cuts the click as well.

## D49: File icons come in sets and take the scheme's colours

**Decision.** A setting chooses one of five sets or none, and another where the colours come from: the
scheme, the set's author, or one muted colour. Symbols stays the default, in the colours of the scheme. A
colour of a drawing becomes the variable of the scheme that is nearest in hue, and parts that would get
the same one become tones of it.

**Status.** The sets and the colours are from the owner 2027-01-02
([#1273](https://github.com/JosephWest2/review_master/issues/1273)). The scheme as the default is proposed.

**What a change must keep.** Nothing is listed per scheme, so a new one needs no work here. Only the chosen
set is loaded. One table, `client/src/icons/kinds.tsv`, has the kinds of file and each set's names for
them. Only drawings that it names are shipped, and only from sets whose drawings, not just their code,
have a licence that allows it.

**Alternatives.** vscode-icons: its drawings are CC BY-SA. The icons of JetBrains' editors: no drawing for
Rust, Python or Go. A filter over the original colours: it dims all alike, and a vivid one still stands out.
