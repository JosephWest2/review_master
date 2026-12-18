# Spec: docs/security.md

**Purpose.** The trust boundaries Review Master has and does not have, and the security
requirements a change must keep, each with its reason and the code or test that enforces it.
**Projected lines: ~110** (33 items, mostly one line each with a code pointer, 8 headings, a
3-line opening). Mechanism (header names, CSP string, descriptor and buffer sizes, ticket
files) stays in the code; the page names the file or test instead.

Sources are at `b7d8fa01`. Item format: what to state — type — source — enforced by.

## Opening (3 lines)

1. The daemon reads source code, takes input from agents and may hold a model key. Below: who can reach it, what is untrusted, and the one place there is no boundary. AGENTS.md (Development) already requires every HTTP route behind the shared loopback checks and no state change on GET: link, do not restate. — reference — overview.md:320

## Web pages and other origins

2. A page from any other origin, including another loopback port, cannot read reviews or drive the daemon: it listens on loopback only and checks host, origin and fetch site; the shell page and static files hold no private data. — requirement — overview.md:324-326; zero-setup.md:111-113 — crates/server/src/lib.rs, crates/server/src/api.rs `same_origin`; crates/rvw/tests/lifecycle.rs `check_client`
3. The browser credential travels in a header, never a cookie. Reason: cookies would reach every loopback port. — requirement + reason — zero-setup.md:113-116 — crates/server/src/api.rs; crates/rvw/tests/lifecycle/viewer.rs `cookie_headers_on_both_browser_landings`
4. Agents and browsers use separate credentials: agents a bearer token from a private file, browsers a paired session per browser that a person can list and revoke and that expires after 30 days idle; the store keeps only a hash. (Commands are on `using.md`; no detail here.) — requirement — overview.md:327-334; zero-setup.md:113-122 — crates/core/src/browsers.rs `expiry_slides_only_on_authenticated_use`; crates/rvw/tests/lifecycle/review.rs `browser_sessions_are_independent_and_revocable`

## Other users on the machine

5. Other unprivileged users cannot reach the store, the agent token or the control socket (private data directory and files). — requirement — overview.md:330-331; zero-setup.md:124 — crates/rvw (install/log 0o600/0o700); lifecycle tests
6. No secret appears in process arguments, child environments, HTTP request lines or logs. — requirement — overview.md:331-332; zero-setup.md:125-126 — crates/rvw/tests/lifecycle/review.rs (trace and daemon.log checks near line 1666)
7. Known limit: while the daemon is down another user could bind its port and serve a page with the same origin's storage. The daemon refuses to start on an occupied port and says so. — limit — overview.md:336-338; zero-setup.md:126-127 — crates/rvw/tests/lifecycle.rs `occupied_port_does_not_prevent_help_or_isolated_startup`

## Processes running as you: no boundary

8. There is no security boundary against a process running as you: an agent with a shell, or code it runs, can read the store and use the control socket to act as you, and a process that can write the store can alter it. The separation prevents mistakes, as D4's hooks do; link D4 for what blocking does and does not protect. — decision + reason — overview.md:339-345; zero-setup.md:128-130; decisions.md:215-220
9. What is kept instead is attribution: an agent recording your choice uses its own session, and the event log tells those apart from choices made in a paired browser; `rvw sessions --history` is the audit. — requirement — zero-setup.md:130-132; overview.md:343-345 — crates/core (sessions in events)

## Repository content is untrusted

10. The parser reads files and never executes them. — requirement — overview.md:349 — crates/intelligence
11. Every Git call is hardened, not only a fallback: no hooks, filters, external diff or text conversion, pager, prompts, filesystem monitor, replacement objects, optional locks or transports (even for promisor remotes), clean environment, system and global configuration ignored where they could name a program. Reason: Git runs programs named in a repository's configuration. — requirement + reason — decisions.md:318-322; code-intelligence.md:96-103 — crates/git/src/command.rs; crates/git/tests/snapshots.rs `configured_programs_cannot_run_during_reads_or_ref_transactions`, `missing_promisor_blob_stays_missing_even_with_file_transport_enabled_locally`
12. The daemon never fetches a missing object; it refuses with a message. Reason: a fetch runs external programs. — requirement + reason — decisions.md:315; code-intelligence.md:1101 — same tests as 11
13. The only writes to a repository are pin refs under `refs/review-master/`; capturing a working tree changes nothing, and a thread on a repository with no review writes nothing. Reason: a repository opened to look at is not yours to change. — requirement — review-model.md:153-158, 645-648 — crates/git/tests/snapshots.rs `worktree_is_raw_ignores_untracked_output_and_never_changes_git`, `standalone_items_and_quotes_read_only_their_paths_and_write_nothing`, `rejects_hostile_tree_components_and_symlinked_pin_directory`
14. Limit a person meets: snapshot limits do not recognise a secret; a small untracked, unignored file such as a stray credentials file goes into a working-tree submission, so the result lists the untracked files that went in and the review shows them. — limit — review-model.md:149-151
15. A repository's `.review-master/config.toml` cannot set anything that runs a tool, names a provider or an address, or changes keys; it can only tighten policy (where it sets policy, the stricter value wins). Reason: a repository you opened is untrusted and so is its settings file. — requirement + reason — configuration.md:193-200, 204-207 — crates/rvw/tests/lifecycle/review.rs `settings_repository_cannot_set_user_controls`
16. A repository's guidance reaches agents only in a part of `get_guidelines` marked as from the repository, never in server instructions, tool descriptions or CLI help. Reason: those are given at connect, before any repository is known, and one session may span several repositories; repository text is something an agent weighs like a README, not an instruction from Review Master. — requirement + reason — configuration.md:383-388 — crates/rvw/tests/lifecycle/review.rs `settings_guidance_matches_discovery_and_live_guidelines`; crates/server/src/settings/tests.rs `saved_policy_marks_original_project_text_even_under_a_local_override`
17. Anything that runs a repository's code (building a precise index, a live language server) is off until turned on for that repository, as a setting. Reason: such tools run build scripts and macros from the change under review. Unbuilt; `planned.md` links here. — requirement + reason — code-intelligence.md:1000-1004, 1021-1024; overview.md:350-351
18. An index found inside a snapshot is repository content: it is checked against the files at both ends of an answer before it is believed, is labelled as from the repository, and where tier 0 reaches a different answer through an import both are listed. Unbuilt; `planned.md` links here. — requirement (unbuilt) — code-intelligence.md:967-982; 950-954 (attached index sampled and refused if built from another tree)

## Untrusted text in the window

19. File contents are drawn as text: the client builds text nodes for every repository string, including HTML and link destinations. — requirement — viewer-api.md:127, 164-165; overview.md:352 — client/src/viewer (no innerHTML in client/src)
20. Text from agents and the assistant (titles, notes, replies, answers, annotations) is restricted Markdown: no HTML, no remote images (images reduce to their description), links show their destination as inert text, and opening a document requests nothing. — requirement — overview.md:352-355, 379-381; viewer-api.md:244-254; decisions.md:916-917 — crates/server/src/viewer/markdown.rs `renders_structure_without_active_content`
21. Rendered repository Markdown runs no embedded HTML (scripts, styles and frames never reach the page) and loads no remote images. — requirement — code-intelligence.md:304-305, 319-321 — crates/server/src/viewer/markdown.rs
22. Mermaid diagrams are drawn in one sandboxed frame with no network access; only pixels, dimensions and an accessible description come back, and diagram links are inert. — requirement — code-intelligence.md:307-311; overview.md:381-382 — client/src/diagram.ts, client/src/diagram-frame.js, diagram CSP built by client/vite.config.ts; desktop/diagrams.mjs
23. The client runs under a content security policy that allows no remote resources. — requirement — overview.md:354-355 — crates/server/src/lib.rs `CSP`
24. Viewer paths are exact keys into saved snapshots, never paths read from disk; symlinks are listed but never opened or followed; viewer reads never capture a new snapshot. — requirement — viewer-api.md:12-15; overview.md:376-379 — crates/rvw/tests/lifecycle/viewer.rs `viewer_reads_only_saved_files_for_a_paired_owner`

## The desktop window

25. The window loads only the daemon origin (other web links go to the system browser) and gives the page nothing more than a browser tab: sandbox, context isolation, no Node integration, no desktop APIs, permission requests, clipboard reads, downloads and new windows denied. — requirement — zero-setup.md:161-166 — desktop/main.cjs; desktop/test.mjs

## Agents, the viewer tools and settings

26. Any agent holding the agents' token can see what you have open and show things in your window. Accepted: that is what the tools are for, and such an agent already runs as you. What it shows is labelled with its source and rendered as in item 20. Link D20. — decision + reason — overview.md:369-371; decisions.md:912-917
27. Any caller can change any setting with no confirmation (D12, link); the defence is visibility: a notice with who changed it and an undo, the change log, and a review keeping the policy and rubric it was submitted under. One line plus link; D12 holds the reason. — decision — overview.md:372-374; configuration.md:141-156; decisions.md:445-447
28. Provider keys are write-only: never returned by any path (settings tools, `rvw config get`, the settings page, the change log, the web client); a key is bound to the address it was entered for and sent nowhere else; changing the address detaches it. Kept in the system keyring with no plaintext fallback and no automatic import from the environment. — requirement — configuration.md:158-162, 175, 178-180; assistant.md:415; decisions.md:469-472 — crates/server/src/settings/tests.rs `write_only_replacement_undo_and_address_binding`, `hand_edit_detaches_key_even_when_the_vault_is_unavailable`; no test for "no plaintext fallback" (writer may note)

## The built-in assistant and voice (planned)

These are decided requirements on unbuilt features; `planned.md` describes the features and links here.

29. Off until a connection is set up, by you in the chat panel or by an agent changing the setting; Review Master never picks up a key or login and starts using it by itself. To list options it checks only whether `ANTHROPIC_API_KEY`/`OPENAI_API_KEY` exist (not their values), which agent commands are on PATH, and whether a local model server answers; it looks nowhere else for credentials. No consent dialog (D12, link). — requirement — zero-setup.md:277-288; overview.md:356-359; decisions.md:462-467
30. Code leaves the machine only when you use the assistant and only to the connection in use, which the chat panel names; it can be turned off globally or per repository. — requirement — assistant.md:416-417; overview.md:366-367
31. Its reach: read-only towards code and disk except your settings (each change shown with undo); it does not check items off, resolve threads or respond; it moves your view only when asked; it has no network tools. It cannot post: it drafts, the draft and the posted comment stay marked as the assistant's, and the receiving agent is told a model drafted it, so model text is never presented as typed by you. Reason: code and notes it reads are untrusted and may carry instructions; these limits leave a hostile file three outcomes — a misleading answer (every claim comes with locations), a misleading draft (the mark), a changed setting (open in D12, link). — requirement + reason — assistant.md:343-372; review-model.md:609-611; overview.md:359-368 — built part: crates/core/src/model.rs Author `assistant_drafted`
32. Run through a coding agent's client, the client is locked down: built-in tools off (edits, shell, web, browser, computer control); none of the user's configuration loaded (MCP servers, hooks, skills, instruction files); started in an empty directory; provider keys removed from its environment (reason: the client might bill the key instead of the subscription picked); no session file except where Review Master puts it; a credential for that one session that opens only the assistant's tools. A client that cannot pass all of these is not offered, and each client and version is tested (tools it really has, what it loaded, how it signed in, what it wrote) before it is offered. — requirement + reason — assistant.md:447-464; zero-setup.md:298-301; decisions.md:368-371; overview.md:346-347
33. Voice: recording only while the key is held or the toggle is on, shown in the UI; audio is never stored; with an on-device or local provider neither audio nor dictated text leaves the machine (unless the model clean-up pass is on); a cloud provider is used only if selected; with a hosted provider, vocabulary hints go to the speech provider and dictated assistant questions to the assistant's provider; text is sent on only after the final transcription. Rewrite as behaviour, not a promise list (AGENTS.md style). — requirement (unbuilt) — voice.md:56-58, 92-103

(Item count: 33.)

## Considered and left out

Rows of kind `requirement` from all 15 maps that this page does not carry are listed in the
requirements.md spec's left-out list (same set; every requirement row is either carried on one of
the two pages or listed there with its destination). The security-area rows below were also
weighed and not carried:

- overview.md:346-348 — repository access restricted to listed directories "later": speculative, not decided (also zero-setup.md:251).
- overview.md:375-382 — viewer API mechanics (content ids, explicit capture actions, link only selects a snapshot): code (crates/server/src/viewer.rs); security-relevant parts carried as 20, 22, 24.
- zero-setup.md:91-110 — pairing ticket file, fragment, 60 s expiry, opener behaviour: code (crates/server/src/api.rs tests `independent_single_use_desktop_tickets`, `expired_grant_is_rejected_even_before_cleanup`; crates/rvw/tests/lifecycle/review.rs `installation_preserves_existing_config_and_pairs_once_per_ticket`, `revoke_all_cancels_pending_pairing`). Snap/Flatpak opener limit → `using.md` if kept.
- zero-setup.md:141-160 — desktop pairing mechanics: desktop/main.cjs, desktop/preload.cjs.
- zero-setup.md:178-198 — socket, descriptor budget, header buffers (64 KiB public, reason: cookies from other ports), deadlines: internal budgets stated in code (crates/rvw, crates/server); tests `idle_http_connections_leave_room_for_commands`, `private_headers_and_authenticated_bodies_have_deadlines`.
- mcp-api.md:1255-1261 — UI API header rules: crates/server/src/api.rs.
- mcp-api.md:110-118 — HTTP contract limits (2 MiB, 90 s, 45 s wait): limits agents hit → `agents.md`, not here.
- configuration.md:98-106 — undo refused after a later change: crates/server/src/settings tests.
- configuration.md:165-177 — `assistant.api_key` name, stdin form, keyring five-second deadline: code and test `settings_stalled_keyring_has_a_deadline_and_does_not_block_submit`; command form → `using.md`/`agents.md` if anywhere.
- decisions.md:215-221 — D4 what blocking protects against: stays in D4; item 8 links it.
- decisions.md:359-367, 372-385 — D10 terms check per agent, cost measurement, December client survey: terms stay in D10 (`decisions/assistant.md`); survey cut by the brief.
- decisions.md:474-488 — D12 open point on the assistant and settings that run code: stays in D12; item 31 links it.
- decisions.md:87-100 — D1 shell: carried as 25 for the security part.
- assistant.md:373-374 — answers restricted Markdown with links only to locations: covered by 20 (the "links only to locations" detail → `planned.md`).
- assistant.md:466-468 — why offer the coding-agent client: product reason → `planned.md`.
- code-intelligence.md:1000-1003 offer-not-automatic "minutes and gigabytes" reason → `planned.md`; security reason carried in 17.
- ui.md:92-102 — viewer never asks notification permission: desktop/test.mjs:527.
- review-model.md:609-612 — carried in 31.
- voice.md:61-64 — settings list → `planned.md` (voice), speculative.

## Handoffs

- **planned.md** — link `security.md` for the assistant's, the precise tiers' and voice's security requirements (items 17, 18, 29–33) rather than restating them; keep there only what the features do. — reference
- **decisions/assistant.md (D10)** — the terms check per coding agent before its option ships (another tool may run the client on the person's login; if no, that agent is not offered). — decision — decisions.md:361-367
- **using.md** — `rvw sessions`, `rvw sessions revoke`, `rvw sessions --history`, pairing again with `rvw open --browser` after revocation or 30 idle days; a Snap or Flatpak browser may be unable to read the pairing file. — product — zero-setup.md:104-106, 117-121; overview.md:343
