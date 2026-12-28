import { createMemo, createSignal, For, on, onMount, Show } from "solid-js";
import { Flag, Hold } from "./Answers";
import { basename, by, type Entry, type Inbox } from "./api";
import { answered, starting } from "./behaviour";
import { Count } from "./Count";
import { is } from "./commands";
import { Icon } from "./Icon";
import { Keys } from "./Overlay";

export function Launcher(props: {
  inbox: Inbox;
  loaded: boolean;
  // The reviews could not be read, and there are none from before.
  failed: boolean;
  settings: () => void;
  active?: string;
  explore: (repo: string) => void;
  close: () => void;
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
            r.response?.option.label,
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
  const repositories = createMemo(() =>
    props.inbox.repositories.filter(matches),
  );
  const pending = createMemo(() => entries(props.inbox.queue));
  const history = createMemo(() => entries(props.inbox.history));
  let input!: HTMLInputElement;
  onMount(() => input.focus());
  function reviews(values: () => Entry[]) {
    return (
      <For each={values().map((e) => e.review.id)}>
        {(id) => {
          const entry = () => values().find((e) => e.review.id === id);
          const r = () => entry()?.review;
          return (
            <div class="entry" classList={{ current: props.active === id }}>
              <button type="button" onClick={() => props.open(id)}>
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
                      <Count
                        n={r()?.items.read ?? 0}
                        total={
                          (r()?.items.read ?? 0) + (r()?.items.unread ?? 0)
                        }
                        unit="read"
                      />
                    )
                  ) : (
                    r()?.status
                  )}{" "}
                  {r()?.response?.option.label}
                </small>
                <small>
                  {new Date(r()?.updated ?? 0).toLocaleString(undefined, {
                    month: "short",
                    day: "numeric",
                    hour: "numeric",
                    minute: "2-digit",
                  })}
                </small>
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
                  <Hold entry={value()} undo={() => props.undo(value())} />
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
        <strong class="brand">rvw</strong>
        <input
          ref={input}
          type="search"
          aria-label="Search reviews and repositories"
          placeholder="Jump to a review or a repository…"
          onInput={(e) => setSearch(e.currentTarget.value)}
          onKeyDown={(e) => {
            if (is(e, "open")) {
              e.preventDefault();
              if (!ready()) return;
              const first = pending()[0] ?? history()[0];
              if (first) props.open(first.review.id);
              else if (search().trim() && repositories().length)
                props.explore(repositories()[0]);
            }
          }}
        />
        <Show when={props.active}>
          <button type="button" onClick={props.close}>
            <Keys id="close" />
            Back to code
          </button>
        </Show>
      </header>
      <div class="launcherScroll">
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
              <p class="hint">No pending reviews</p>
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
            <div class="spacer" />
            <button
              class="settingsButton"
              type="button"
              aria-label="Settings"
              title="Settings"
              aria-haspopup="dialog"
              onClick={props.settings}
            >
              <Icon name="settings" />
            </button>
          </div>
          <For each={repositories()}>
            {(path) => (
              <div class="repository">
                <button
                  type="button"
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
                <button
                  type="button"
                  title="Show only its reviews"
                  aria-label={`Show only reviews of ${basename(path)}`}
                  aria-pressed={repo() === path}
                  onClick={() => setRepo(repo() === path ? "" : path)}
                >
                  <Icon name="filter" />
                </button>
              </div>
            )}
          </For>
        </div>
      </div>
    </section>
  );
}
