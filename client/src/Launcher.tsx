import {
  createMemo,
  createSignal,
  createUniqueId,
  For,
  on,
  onCleanup,
  onMount,
  Show,
} from "solid-js";
import { answerName, Flag, Hold } from "./Answers";
import {
  basename,
  by,
  called,
  type Entry,
  type Inbox,
  type ListSummary,
} from "./api";
import { answered, starting } from "./behaviour";
import { Count } from "./Count";
import { choice, desktop } from "./commands";
import { Icon } from "./Icon";
import { Keys } from "./Overlay";

// Another year is named.
export function when(time: number) {
  const date = new Date(time);
  const now = new Date().getFullYear();
  return date.toLocaleString(undefined, {
    year: date.getFullYear() === now ? undefined : "numeric",
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
}

/** Who wrote a reading list. */
export const writer = (list?: ListSummary) =>
  list?.session ? called(list.session) : "You";

export function Launcher(props: {
  inbox: Inbox;
  loaded: boolean;
  // The reviews could not be read, and there are none from before.
  failed: boolean;
  settings: () => void;
  // What is wrong with config.toml, for the gear.
  fileWarning?: string;
  active?: string;
  explore: (repo: string) => void;
  openList: (list: ListSummary) => void;
  close: () => void;
  typed: () => void;
  // New reviews that have not been on the screen here.
  news: string[];
  seen: (ids: string[]) => void;
  open: (id: string) => void;
  resolve: (id: string) => void;
  undo: (entry: Entry) => void;
  setFlag: (id: string, flagged: boolean) => void;
}) {
  const [search, setSearch] = createSignal("");
  const [sort, setSort] = starting("launcher.sort");
  const [repo, setRepo] = createSignal("");
  const [mode, setMode] = starting("launcher.mode");
  const [flaggedOnly, setFlaggedOnly] = starting("launcher.flagged_only");
  // Keep a second click on the same review until the filter changes.
  const cleared = createMemo(
    on([flaggedOnly, search, mode, repo], () => new Set<string>()),
  );
  const [resolved, setResolved] = starting("launcher.show_resolved");
  const matches = (s: string) =>
    s.toLowerCase().includes(search().toLowerCase().trim());
  function entries(items: Entry[]) {
    const selected = items.filter(
      ({ review: r, flagged }) =>
        (!flaggedOnly() || flagged || cleared().has(r.id)) &&
        (!repo() || r.scope === repo()) &&
        (mode() === "any" || r.mode === mode()) &&
        matches(
          [
            r.title,
            r.agent,
            r.session,
            r.scope,
            r.id,
            answerName(r.response),
          ].join(" "),
        ),
    );
    const time = (entry: Entry) =>
      entry.held?.response.answered_at ?? entry.review.updated;
    return selected.sort((a, b) =>
      sort() === "title"
        ? a.review.title.localeCompare(b.review.title)
        : (time(b) - time(a)) * (sort() === "newest" ? 1 : -1),
    );
  }
  // The settings decide which reviews come first, or at all.
  const ready = () => props.loaded && answered();
  // A typed path opens a folder that is not in the list yet.
  const repositories = createMemo(() => {
    const found = props.inbox.repositories.filter(matches);
    const path = search().trim();
    return /^[/~]/.test(path) && !found.includes(path)
      ? [...found, path]
      : found;
  });
  // Many of them would push the reviews that are resolved out of sight.
  const [everyList, setEveryList] = createSignal(false);
  const listed = () =>
    everyList() || search() ? lists() : lists().slice(0, 5);
  const pending = createMemo(() => entries(props.inbox.queue));
  const history = createMemo(() => entries(props.inbox.history));
  // They have no mode and no flag, so a choice of those leaves them out.
  const lists = createMemo(() => {
    const found = props.inbox.lists.filter(
      (l) =>
        !flaggedOnly() &&
        mode() === "any" &&
        (!repo() || l.repo === repo()) &&
        matches([l.title, l.session, l.repo].join(" ")),
    );
    if (sort() === "title")
      return found.sort((a, b) => a.title.localeCompare(b.title));
    return sort() === "newest" ? found : found.reverse();
  });
  // Enter opens the row that was typed in full, such as a path, or the first
  // one, until the arrows choose another. New reviews can come in above it, so
  // it is known by its review or path. With nothing typed, it opens no project
  // that was not chosen.
  const [picked, setPicked] = createSignal("");
  const rows = createMemo(() => [
    ...pending().map((e) => e.review.id),
    ...listed().map((l) => l.list_id),
    ...(resolved() || search() ? history() : []).map((e) => e.review.id),
    ...repositories(),
  ]);
  const chosen = () => {
    if (!ready()) return;
    const all = rows();
    return (
      [picked(), search().trim()].find((row) => all.includes(row)) ??
      all.find((row) => search().trim() || row.startsWith("rv_"))
    );
  };
  const prefix = createUniqueId();
  const rowId = (row: string) => `${prefix}-${encodeURIComponent(row)}`;
  function choose(step: number) {
    const all = rows();
    const at = all.indexOf(chosen() ?? "") + step;
    const row = all[Math.max(0, Math.min(at, all.length - 1))];
    if (!row) return;
    setPicked(row);
    document.getElementById(rowId(row))?.scrollIntoView({ block: "nearest" });
  }
  // One that a filter hides, or that is scrolled away, under a dialog or gone in
  // a moment was not seen.
  let before: string[] = [];
  const looks = setInterval(() => {
    const here = document.hasFocus() && !document.hidden;
    const now = props.news.filter((id) => {
      const row = here && document.getElementById(rowId(id));
      if (!row) return false;
      const { left, top, width, height } = row.getBoundingClientRect();
      const x = left + width / 2;
      return row.contains(document.elementFromPoint(x, top + height / 2));
    });
    const seen = now.filter((id) => before.includes(id));
    before = now;
    if (seen.length) props.seen(seen);
  }, 500);
  onCleanup(() => clearInterval(looks));
  const filtered = () => {
    const listed = pending().map((e) => e.review.id);
    return props.news.filter((id) => !listed.includes(id)).length;
  };
  let input!: HTMLInputElement;
  onMount(() => {
    input.focus();
    const folder = (e: Event) =>
      props.explore((e as CustomEvent<string>).detail);
    document.addEventListener("rvw-folder", folder);
    onCleanup(() => document.removeEventListener("rvw-folder", folder));
  });
  function openList(id: string) {
    const list = lists().find((l) => l.list_id === id);
    if (list) props.openList(list);
  }
  function reviews(values: () => Entry[]) {
    return (
      <For each={values().map((e) => e.review.id)}>
        {(id) => {
          const entry = () => values().find((e) => e.review.id === id);
          const r = () => entry()?.review;
          return (
            <div
              class="entry pressable"
              classList={{
                current: props.active === id,
                chosen: chosen() === id,
              }}
            >
              <button
                type="button"
                id={rowId(id)}
                onClick={() => props.open(id)}
              >
                <span class="cut">
                  <Show when={entry()?.new_activity}>
                    <span class="dot" /> New activity ·{" "}
                  </Show>
                  {r()?.title}
                  <small class="cut">
                    {basename(r()?.scope ?? "")} · {by(r())} · Revision{" "}
                    {r()?.latest_revision}
                  </small>
                </span>
                <Show when={r()?.mode === "blocking"}>
                  <span class="badge">Blocking</span>
                </Show>
                <small>
                  {r()?.status === "pending" ? (
                    entry()?.held?.response.revision ===
                    r()?.latest_revision ? (
                      "Held"
                    ) : (
                      <Show
                        when={(r()?.items.read ?? 0) + (r()?.items.unread ?? 0)}
                      >
                        {(total) => (
                          <Count
                            n={r()?.items.read ?? 0}
                            total={total()}
                            unit="read"
                          />
                        )}
                      </Show>
                    )
                  ) : (
                    // Without an answer, its name says the same.
                    (r()?.status !== "responded" || r()?.response?.option) &&
                    r()?.status
                  )}{" "}
                  {answerName(r()?.response)}
                </small>
                <small>{when(r()?.updated ?? 0)}</small>
              </button>
              <Flag
                compact
                label={`Flag ${r()?.title}`}
                pressed={!!entry()?.flagged}
                toggle={() => {
                  if (flaggedOnly() && entry()?.flagged) cleared().add(id);
                  props.setFlag(id, !entry()?.flagged);
                }}
              />
              <Show when={!!entry()?.held?.due && entry()}>
                {(value) => (
                  <Hold
                    named
                    entry={value()}
                    undo={() => props.undo(value())}
                  />
                )}
              </Show>
              <Show
                when={
                  !entry()?.held &&
                  ["pending", "responded"].includes(r()?.status ?? "")
                }
              >
                <button
                  type="button"
                  class="resolve"
                  aria-label={`Close review ${r()?.title}`}
                  title="Close review"
                  onClick={() => props.resolve(id)}
                >
                  <Icon name="close" />
                </button>
              </Show>
              <Show when={r()?.response?.note?.trim()}>
                <details>
                  <summary>Message</summary>
                  <p>{r()?.response?.note}</p>
                </details>
              </Show>
            </div>
          );
        }}
      </For>
    );
  }
  return (
    <section class="launcher" data-area="launcher" aria-label="Launcher">
      <header>
        <div class="start">
          <Show when={props.active}>
            <button type="button" class="back" onClick={props.close}>
              <Icon name="left" />
              <Keys id="close" />
              Back to code
            </button>
          </Show>
          <strong class="brand">rvw</strong>
        </div>
        <input
          ref={input}
          type="search"
          aria-label="Search reviews and repositories"
          placeholder="Jump to a review or a repository…"
          aria-controls={`${prefix}-rows`}
          aria-activedescendant={chosen() && rowId(chosen() ?? "")}
          onInput={(e) => {
            setSearch(e.currentTarget.value);
            setPicked("");
            props.typed();
          }}
          onKeyDown={(e) => {
            const id = choice(e, "open", "choose_previous", "choose_next");
            if (!id) return;
            e.preventDefault();
            const row = chosen();
            if (id !== "open") choose(id === "choose_next" ? 1 : -1);
            else if (row?.startsWith("rv_")) props.open(row);
            else if (row?.startsWith("rl_")) openList(row);
            else if (row) props.explore(row);
          }}
        />
        <button
          class="settingsButton"
          type="button"
          classList={{ warning: !!props.fileWarning }}
          aria-label="Settings"
          aria-description={props.fileWarning}
          title={props.fileWarning ?? "Settings"}
          aria-haspopup="dialog"
          onClick={props.settings}
        >
          <Icon name="settings" />
        </button>
      </header>
      <div class="launcherScroll" id={`${prefix}-rows`}>
        <div class="queue" aria-busy={!ready() && !props.failed}>
          <Show
            when={ready()}
            fallback={
              <p class="hint">
                {props.failed
                  ? "The reviews could not be read."
                  : "Loading reviews…"}
              </p>
            }
          >
            <div class="flex">
              <h2>Reviews</h2>
              <small>{pending().length} open</small>
              <select
                aria-label="Blocking filter"
                value={mode()}
                onChange={(e) =>
                  setMode(e.currentTarget.value as ReturnType<typeof mode>)
                }
              >
                <option value="any">Any mode</option>
                <option value="blocking">Blocking</option>
                <option value="non_blocking">Non-blocking</option>
              </select>
              <Flag
                label="Flagged"
                pressed={flaggedOnly()}
                toggle={() => {
                  if (!flaggedOnly()) setResolved(true);
                  setFlaggedOnly(!flaggedOnly());
                }}
              />
              <Show when={repo()}>
                <button type="button" class="link" onClick={() => setRepo("")}>
                  {basename(repo())} ×
                </button>
              </Show>
              <span role="status">
                <Show when={filtered()}>
                  <button
                    type="button"
                    class="link"
                    title="Show them without a search or filter"
                    onClick={() => {
                      input.value = "";
                      setSearch("");
                      setMode("any");
                      setFlaggedOnly(false);
                      setRepo("");
                    }}
                  >
                    {filtered()} new not shown
                  </button>
                </Show>
              </span>
              <select
                aria-label="Sort reviews"
                value={sort()}
                onChange={(e) =>
                  setSort(e.currentTarget.value as ReturnType<typeof sort>)
                }
              >
                <option value="newest">Newest</option>
                <option value="oldest">Oldest</option>
                <option value="title">Title</option>
              </select>
            </div>
            {reviews(pending)}
            <Show when={!pending().length}>
              <p class="hint">
                <Show
                  when={
                    search() ||
                    props.inbox.queue.length + props.inbox.history.length
                  }
                  fallback={
                    <>
                      Reviews come from a coding agent. Connect yours with{" "}
                      <code>rvw install</code>, then ask it for a review of its
                      work.
                    </>
                  }
                >
                  {search() && !history().length && !lists().length
                    ? "Nothing matches"
                    : "No pending reviews"}
                </Show>
              </p>
            </Show>
            <Show when={lists().length}>
              <div class="flex explanations">
                <h2>Explanations</h2>
              </div>
              <For each={listed().map((l) => l.list_id)}>
                {(id) => {
                  const list = () => lists().find((l) => l.list_id === id);
                  return (
                    <div
                      class="entry pressable"
                      classList={{ chosen: chosen() === id }}
                    >
                      <button
                        type="button"
                        id={rowId(id)}
                        onClick={() => openList(id)}
                      >
                        <span class="cut">
                          {list()?.title}
                          <small class="cut">
                            {basename(list()?.repo ?? "")} · {writer(list())}
                          </small>
                        </span>
                        <small>
                          <Count
                            n={list()?.read ?? 0}
                            total={list()?.total ?? 0}
                            unit="read"
                          />
                        </small>
                        <small>{when(list()?.at ?? 0)}</small>
                      </button>
                    </div>
                  );
                }}
              </For>
              <Show when={listed().length < lists().length}>
                <button
                  type="button"
                  class="link"
                  onClick={() => setEveryList(true)}
                >
                  All {lists().length}
                </button>
              </Show>
            </Show>
            <button
              type="button"
              class="resolved"
              aria-expanded={resolved() || !!search()}
              onClick={() => setResolved(!resolved())}
            >
              <Icon name="arrow" />
              Resolved · {history().length}
            </button>
            <Show when={resolved() || search()}>{reviews(history)}</Show>
          </Show>
        </div>
        <div class="repos">
          <div class="flex">
            <h2>Repositories</h2>
          </div>
          <For each={repositories()}>
            {(path) => (
              <div
                class="repository pressable"
                classList={{ chosen: chosen() === path }}
              >
                <button
                  type="button"
                  id={rowId(path)}
                  title={path}
                  aria-label={`Explore ${basename(path)}`}
                  onClick={() => props.explore(path)}
                >
                  <span class="cut">
                    <strong>{basename(path)}</strong>
                    <small class="cut">{path}</small>
                  </span>
                  <span>Explore</span>
                </button>
                <Show when={props.inbox.repositories.includes(path)}>
                  <button
                    type="button"
                    title="Show only its reviews"
                    aria-label={`Show only reviews of ${basename(path)}`}
                    aria-pressed={repo() === path}
                    onClick={() => setRepo(repo() === path ? "" : path)}
                  >
                    <Icon name="filter" />
                  </button>
                </Show>
              </div>
            )}
          </For>
          <Show when={ready() && !repositories().length}>
            <p class="hint">
              {search() && "Nothing matches. "}Type the path of a folder above
              to open it, or run <code>rvw .</code> in it.
            </p>
          </Show>
          <Show when={desktop}>
            <button
              type="button"
              class="btn"
              onClick={() =>
                document.dispatchEvent(new Event("rvw-choose_folder"))
              }
            >
              Open a folder…
            </button>
          </Show>
        </div>
      </div>
    </section>
  );
}
