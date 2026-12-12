import {
  batch,
  createEffect,
  createMemo,
  createSignal,
  For,
  Match,
  onCleanup,
  onMount,
  Show,
  Switch,
} from "solid-js";
import { AnswerButtons, Gate, Hold, Policy, Respond, Summary } from "./Answers";
import {
  type Choice,
  type Comparison,
  checked,
  checkItem,
  type Entry,
  type Inbox,
  type Item,
  removeItem,
  request,
  type View,
} from "./api";
import { Code, markdown, openRows } from "./Code";
import { type Command, dispatch } from "./commands";
import { feedback } from "./comments/Feedback";
import { Explorer, type ExplorerActions } from "./Explorer";
import { type Notice, stream } from "./events";
import { Icon } from "./Icon";
import { Launcher } from "./Launcher";
import { Markdown } from "./Markdown";
import { itemPlace, link, type Place, remember } from "./navigation";
import { Overlay } from "./Overlay";
import { Palette } from "./Palette";
import { AddItem, Reading } from "./Reading";
import { type FileInfo, query } from "./viewer/rows";
import type { Viewer } from "./viewer/target";

type Panel = "policy" | "add" | "respond" | "commands" | "line";
interface Message {
  text: string;
  action?: string;
  run?: () => void;
}
export function App() {
  const [view, setView] = createSignal<View>();
  const [place, setPlace] = createSignal<Place>();
  const [source, setSource] = createSignal<FileInfo>();
  const [viewer, setViewer] = createSignal<Viewer>();
  const [inbox, setInbox] = createSignal<Inbox>({
    queue: [],
    history: [],
    repositories: [],
  });
  const [launcher, setLauncher] = createSignal(!link().review_id);
  const narrow = window.matchMedia("(max-width: 57rem)");
  const [sidebar, setSidebar] = createSignal(!narrow.matches);
  const resize = () => setSidebar(!narrow.matches);
  const dismissSidebar = () => {
    if (narrow.matches) setSidebar(false);
  };
  const [hidden, setHidden] = createSignal(false);
  const [summary, setSummary] = createSignal(false);
  const [expanded, setExpanded] = createSignal(false);
  const [panel, setPanel] = createSignal<Panel>();
  const [choice, setChoice] = createSignal<Choice>();
  const [split, setSplit] = createSignal(false);
  const [changes, setChanges] = createSignal(false);
  const [wrap, setWrap] = createSignal(
    localStorage.getItem("rvw.wrap") === "true",
  );
  const [rendered, setRendered] = createSignal<boolean>();
  const [documentMode, setDocumentMode] = createSignal(false);
  const [status, setStatus] = createSignal("");
  const [offline, setOffline] = createSignal("");
  const [messages, setMessages] = createSignal<Message[]>([]);
  const [ready, setReady] = createSignal(false);
  const [previousBase, setPreviousBase] = createSignal<string>();
  let explorer: ExplorerActions | undefined;
  let compare!: HTMLSelectElement;
  let navigation = 0,
    refreshId = 0,
    initialized = false,
    checking = false,
    focusNext = false;
  const entry = () => view()?.entry;
  const review = () => entry()?.review;
  const rev = () => view()?.revision;
  const items = () => rev()?.items ?? [];
  const path = () => place()?.target?.path;
  const current = createMemo(() =>
    items().find(
      (i) =>
        i.id === place()?.item &&
        JSON.stringify(i.target) === JSON.stringify(place()?.target),
    ),
  );
  const compared = createMemo(() =>
    place()?.base_revision === undefined
      ? !!rev()?.payload.base
      : place()?.base_revision !== null,
  );
  const destination = () => ({
    review_id: review()?.id ?? "",
    revision: rev()?.revision ?? 0,
  });
  const snapshot = createMemo<Comparison>(
    () => ({
      review_id: place()?.review_id ?? "",
      revision: place()?.revision ?? 0,
      base_revision: place()?.base_revision,
    }),
    { review_id: "", revision: 0 },
    {
      equals: (a, b) =>
        a?.review_id === b.review_id &&
        a?.revision === b.revision &&
        a?.base_revision === b.base_revision,
    },
  );
  // Only reload the tree when its query or the list's file membership
  // changes. In particular a check, title edit or note leaves it intact.
  const scope = createMemo(() => entry()?.review.scope ?? "");
  const membership = createMemo(() =>
    JSON.stringify(items().map((i) => [i.id, i.target.path])),
  );
  const [painted, setPainted] = createSignal<Comparison>();
  const deferTree = createMemo(
    () =>
      !!place()?.target &&
      !place()?.target?.missing &&
      painted() !== snapshot(),
  );
  const layout = () => ({
    layout: split() ? ("split" as const) : ("unified" as const),
    changes_only: compared() && changes(),
  });
  const input = createMemo(() => {
    const target = place()?.target;
    if (target) return query(snapshot(), target, layout());
  });
  const active = () =>
    review()?.status === "pending" || review()?.status === "responded";
  const editable = () =>
    active() && rev()?.revision === review()?.latest_revision;
  const canAnswer = () => active() && !view()?.response;
  const policyWarning = () =>
    !!(rev()?.payload.policy_notice || rev()?.warnings.length);
  function notify(text: string, action?: string, run?: () => void) {
    setMessages((messages) => [...messages, { text, action, run }]);
  }
  const fail = (e: unknown) =>
    notify(e instanceof Error ? e.message : String(e));
  const comments = feedback(
    view,
    snapshot,
    viewer,
    source,
    active,
    refresh,
    fail,
  );
  function setting(event: Notice) {
    if (event.name === "settings.warning") {
      notify(
        `Policy warning · ${event.repo ?? ""} ${JSON.stringify(event.warnings ?? event)}`,
      );
      return;
    }
    const text = event.changes
      ?.map(
        (c) =>
          `${c.key} → ${JSON.stringify(c.after)}${c.scope ? ` · ${c.scope}` : ""}`,
      )
      .join(", ");
    notify(`${event.by} changed ${text}`, "Undo", () =>
      act("undo_settings", { id: event.id }),
    );
  }
  function blocking(item: Entry) {
    const r = item.review;
    const title = `Blocking review · ${r.title}`;
    notify(title, "Open", () => open({ review_id: r.id }));
    if ("Notification" in window && Notification.permission === "granted") {
      const alert = new Notification(title, { body: r.scope, tag: r.id });
      alert.onclick = () => {
        window.focus();
        open({ review_id: r.id });
      };
    }
  }
  let latestRefresh: Promise<void>;
  function refresh() {
    latestRefresh = loadState(++refreshId);
    return latestRefresh;
  }
  async function loadState(id: number): Promise<void> {
    const shown = place();
    const [next, updated] = await Promise.all([
      request<Inbox>("inbox"),
      shown
        ? request<View>("get_review", {
            review_id: shown.review_id,
            revision: shown.revision,
          })
        : undefined,
    ]);
    if (refreshId !== id) return latestRefresh;
    if (initialized)
      for (const item of next.queue) {
        const r = item.review;
        if (
          r.mode === "blocking" &&
          !inbox().queue.some(
            (e) =>
              e.review.id === r.id &&
              e.review.latest_revision === r.latest_revision,
          ) &&
          !inbox().history.some(
            (e) =>
              e.review.id === r.id &&
              e.review.latest_revision === r.latest_revision,
          )
        )
          blocking(item);
      }
    initialized = true;
    setInbox(next);
    if (
      updated &&
      shown?.review_id === place()?.review_id &&
      shown?.revision === place()?.revision
    ) {
      const old = current();
      const options = rev()?.options;
      if (
        options &&
        JSON.stringify(options) === JSON.stringify(updated.revision.options)
      )
        updated.revision.options = options;
      setView(updated);
      if (old && !current())
        notify("The list changed. Select an item again to check it off.");
    }
  }
  async function act(action: string, data: object) {
    try {
      await request(action, data);
      await refresh();
    } catch (error) {
      fail(error);
      refresh().catch(fail);
    }
  }
  const closePanel = () => setPanel(undefined);
  function modal(name: Panel) {
    setSummary(false);
    setPanel(name);
  }
  function answer(option?: Choice) {
    setChoice(option);
    modal("respond");
  }
  function save() {
    const here = place();
    if (here)
      remember(
        { ...here, position: viewer()?.position() ?? here.position },
        true,
      );
  }
  function move(next: Place, replace = false, focus = true) {
    if (!replace) {
      save();
      dismissSidebar();
    }
    focusNext = focus;
    batch(() => {
      setExpanded(false);
      setRendered(undefined);
      setDocumentMode(false);
      setReady(false);
      setPlace(next);
    });
    remember(next, replace);
  }
  function go(item: Item) {
    move(itemPlace(snapshot(), item));
  }
  function file(path: string) {
    move({ ...snapshot(), target: { path } });
  }
  function preserve(action: () => void) {
    const here = place();
    if (!here) return;
    const position = viewer()?.position();
    const focused = document.activeElement?.classList.contains("code") ?? false;
    batch(() => {
      action();
      focusNext = focused;
      setPlace({ ...here, position });
    });
  }
  function comparison(value?: number | null) {
    const here = place();
    if (!here) return;
    move({ ...here, base_revision: value, position: viewer()?.position() });
  }
  async function open(route: Partial<Place>, replace = false, restore = false) {
    const id = ++navigation;
    if (!route.review_id) {
      setLauncher(true);
      return;
    }
    try {
      let observed = refreshId;
      let data = await request<View>("get_review", {
        review_id: route.review_id,
        revision: route.revision,
      });
      if (navigation !== id) return;
      let initial: string | undefined;
      if (review()?.id !== route.review_id) {
        try {
          const { settings } = await request<{ settings: { value: string }[] }>(
            "get_setting",
            { setting: "viewer.default_layout", repo: data.entry.review.scope },
          );
          initial = settings[0].value;
        } catch (error) {
          fail(error);
          initial = "unified";
        }
        if (navigation !== id) return;
      }
      // A refresh during either request read the previously open review.
      // Re-read the chosen revision before publishing a possibly stale view.
      while (observed !== refreshId) {
        observed = refreshId;
        data = await request<View>("get_review", {
          review_id: route.review_id,
          revision: data.revision.revision,
        });
        if (navigation !== id) return;
      }
      const revision = data.revision;
      const snapshot = {
        review_id: route.review_id,
        revision: revision.revision,
        base_revision: route.base_revision,
      };
      const target = route.item
        ? revision.items.find((i) => i.id === route.item)
        : revision.items[0];
      const next: Place = route.target
        ? ({ ...snapshot, ...route } as Place)
        : target
          ? itemPlace(snapshot, target)
          : snapshot;
      if (route.item && !target)
        notify("This item is no longer on the reading list.");
      if (!restore && !replace) save();
      if (!restore) remember(next, replace);
      dismissSidebar();
      setPreviousBase(undefined);
      focusNext = true;
      batch(() => {
        if (initial) {
          setSplit(initial === "split");
          setChanges(initial === "changes_only");
        }
        setView(data);
        setExpanded(false);
        setRendered(undefined);
        setReady(false);
        setPlace(next);
        setLastItem(next.item);
        setLauncher(false);
        setSummary(false);
        closePanel();
      });
      document.title = `${revision.title} · Review Master`;
      request("opened", { review_id: route.review_id }).catch(fail);
      if (revision.revision > 1) {
        request<View>("get_review", {
          ...snapshot,
          revision: revision.revision - 1,
        })
          .then((v) => {
            if (navigation === id)
              setPreviousBase(v.revision.payload.base?.commit ?? "");
          })
          .catch(fail);
      }
    } catch (error) {
      fail(error);
      setLauncher(true);
    }
  }
  function switchTo(n: number) {
    const item = place()?.item;
    open({ review_id: review()?.id, revision: n, item });
  }
  function nextItem(direction: number, skipRead = false) {
    const list = items();
    const start = list.findIndex((i) => i.id === place()?.item);
    for (let i = start + direction; i >= 0 && i < list.length; i += direction) {
      const item = list[i];
      if (!(hidden() || skipRead) || !checked(view()?.checks ?? {}, item))
        return item;
    }
  }
  function step(direction: number) {
    const item = nextItem(direction);
    if (item) go(item);
  }
  async function check(item: Item, read: boolean, advance = false) {
    if (checking) return;
    const here = place();
    checking = true;
    try {
      await checkItem(destination(), item, read);
      await refresh();
      if (
        advance &&
        here === place() &&
        current() &&
        checked(view()?.checks ?? {}, item)
      ) {
        const next = nextItem(1, true);
        if (next) go(next);
      }
    } catch (e) {
      fail(e);
      await refresh().catch(fail);
    } finally {
      checking = false;
    }
  }
  async function remove(item: Item) {
    try {
      await removeItem(destination(), item);
      await refresh();
    } catch (e) {
      fail(e);
      refresh().catch(fail);
    }
  }
  createEffect(() => {
    const item = nextItem(1);
    if (ready() && item && !item.target.missing) {
      const input = query(snapshot(), item.target, layout());
      const timer = setTimeout(() => openRows(input), 0);
      onCleanup(() => clearTimeout(timer));
    }
  });
  function reveal(filter = false) {
    setSidebar(true);
    if (filter) explorer?.filter();
    else explorer?.reveal();
  }
  function toggleWrap() {
    preserve(() => setWrap(!wrap()));
    localStorage.setItem("rvw.wrap", String(wrap()));
  }
  function toggleDocument() {
    preserve(() => setRendered(!documentMode()));
  }
  function commands(): Command[] {
    const compareOn = compared();
    return [
      ...comments.commands(),
      ...(viewer()?.commands() ?? []),
      {
        name: "Reviews and repositories",
        key: "l",
        run: () => setLauncher(true),
      },
      {
        name: "Toggle left panel",
        key: "[",
        run: () => setSidebar(!sidebar()),
      },
      { name: "Review summary", key: "i", run: () => setSummary(!summary()) },
      { name: "Rubric and policy", run: () => modal("policy") },
      { name: "Respond", key: "r", run: () => answer(), enabled: canAnswer() },
      { name: "Add item", run: () => modal("add"), enabled: editable() },
      { name: "Next item", key: "j", run: () => step(1) },
      { name: "Previous item", key: "k", run: () => step(-1) },
      {
        name: "Return to current item",
        key: "b",
        run: () => {
          const item = items().find((i) => i.id === lastItem());
          if (item) go(item);
        },
      },
      {
        name: "Check off and next",
        key: "x",
        run: () => {
          const item = current();
          if (item) check(item, true, true);
        },
        enabled: !!current(),
      },
      { name: "Reveal file", key: "e", run: () => reveal() },
      { name: "Filter files", key: "Shift-e", run: () => reveal(true) },
      {
        name: "Toggle comparison",
        key: "d",
        run: () =>
          comparison(
            compareOn
              ? null
              : rev()?.payload.base
                ? undefined
                : (rev()?.revision ?? 1) - 1,
          ),
        enabled: !!rev()?.payload.base || (rev()?.revision ?? 0) > 1,
      },
      { name: "Compare with", key: "Shift-d", run: () => compare.focus() },
      {
        name: "Toggle split",
        key: "s",
        run: () => preserve(() => setSplit(!split())),
        enabled: compareOn,
      },
      {
        name: "Toggle changes only",
        key: "z",
        run: () => preserve(() => setChanges(!changes())),
        enabled: compareOn,
      },
      {
        name: "Next change",
        key: "Alt-ArrowDown",
        run: () => viewer()?.change(1),
        enabled: compareOn,
      },
      {
        name: "Previous change",
        key: "Alt-ArrowUp",
        run: () => viewer()?.change(-1),
        enabled: compareOn,
      },
      { name: "Wrap lines", key: "y", run: toggleWrap },
      {
        name: "Toggle Markdown",
        key: "m",
        run: toggleDocument,
        enabled: markdown(path()),
      },
      {
        name: "Go to line",
        key: "Ctrl-g",
        run: () => modal("line"),
        enabled: !!viewer(),
      },
      { name: "Focus code", key: "Escape", run: () => viewer()?.focus() },
      { name: "Back", key: "Alt-ArrowLeft", run: () => history.back() },
      { name: "Forward", key: "Alt-ArrowRight", run: () => history.forward() },
      ...["?", "p", "Ctrl-Shift-p"].map((key) => ({
        name: "Commands and keys",
        key,
        run: () => modal("commands"),
      })),
    ];
  }
  const [lastItem, setLastItem] = createSignal<string>();
  createEffect(() => {
    const id = place()?.item;
    if (id) setLastItem(id);
  });
  function key(e: KeyboardEvent) {
    if (panel() || e.isComposing || e.defaultPrevented || !document.hasFocus())
      return;
    if (
      comments.visible() &&
      (e.ctrlKey || e.metaKey) &&
      e.shiftKey &&
      e.key.toLowerCase() === "p"
    ) {
      e.preventDefault();
      modal("commands");
      return;
    }
    if (e.key === "Escape") {
      if (comments.visible()) {
        comments.close();
        return;
      }
      if (launcher() && view()) {
        setLauncher(false);
        return;
      }
      if (summary()) {
        setSummary(false);
        return;
      }
      dismissSidebar();
      if (document.activeElement?.matches("input,select,textarea"))
        viewer()?.focus();
    }
    if (!launcher() && view()) dispatch(commands(), e);
  }
  const back = (e: PopStateEvent) => open(e.state ?? link(), true, true);
  onMount(() => {
    narrow.addEventListener("change", resize);
    document.addEventListener("keydown", key);
    window.addEventListener("popstate", back);
    const controller = new AbortController();
    stream(controller.signal, refresh, setting, setOffline);
    open(history.state ?? link(), true);
    onCleanup(() => {
      controller.abort();
      narrow.removeEventListener("change", resize);
      document.removeEventListener("keydown", key);
      window.removeEventListener("popstate", back);
    });
  });
  const undo = (review_id: string) => act("undo_response", { review_id });
  const num = () => rev()?.revision ?? 1;
  const latest = () => review()?.latest_revision ?? 1;
  const stale = () => num() !== latest();
  const compareValue = () =>
    place()?.base_revision === undefined
      ? rev()?.payload.base
        ? "submitted"
        : "none"
      : String(place()?.base_revision ?? "none");
  const label = (name?: string) =>
    name?.match(/^[a-f0-9]{40,}$/) ? name.slice(0, 8) : name;
  return (
    <div class="app">
      <Show when={view()}>
        {(data) => (
          <>
            <header class="top" inert={launcher()}>
              <button
                type="button"
                class="panelButton"
                aria-label="Toggle left panel"
                aria-pressed={sidebar()}
                onClick={() => setSidebar(!sidebar())}
              >
                <Icon name="panel" />
              </button>
              <button
                type="button"
                class="brand btn"
                aria-label="Launcher"
                onClick={() => setLauncher(true)}
              >
                rvw <Icon name="down" />
              </button>
              <h1 class="cut" title={rev()?.title}>
                {rev()?.title}
              </h1>
              <Show when={review()?.mode === "blocking"}>
                <span class="badge">Blocking</span>
              </Show>
              <Show when={stale()}>
                <button
                  type="button"
                  class="link"
                  onClick={() => switchTo(latest())}
                >
                  r{num()} · Open newer revision {latest()}
                </button>
              </Show>
              <div class="spacer" />
              <button
                type="button"
                class="btn"
                aria-expanded={summary()}
                onClick={() => setSummary(!summary())}
              >
                Summary
              </button>
              <Show when={entry()?.held}>
                <Hold
                  entry={data().entry}
                  undo={() => undo(data().entry.review.id)}
                />
              </Show>
              <Show
                when={canAnswer() && !entry()?.held}
                fallback={
                  <Show when={!entry()?.held}>
                    <span class="response cut">
                      <Show when={data().response} fallback={review()?.status}>
                        {(answer) => (
                          <>
                            {answer().option.label}{" "}
                            <Gate option={answer().option} />
                          </>
                        )}
                      </Show>{" "}
                      · r{num()}
                    </span>
                  </Show>
                }
              >
                <div class="answers">
                  <AnswerButtons view={data()} choose={answer} />
                </div>
                <button
                  type="button"
                  class="btn compact"
                  onClick={() => answer()}
                >
                  Respond
                </button>
              </Show>
            </header>
            <div class="workspace" inert={launcher()}>
              <Show when={sidebar()}>
                <button
                  type="button"
                  class="scrim"
                  aria-label="Dismiss left panel"
                  onClick={dismissSidebar}
                />
              </Show>
              <aside hidden={!sidebar()}>
                <Reading
                  items={items()}
                  checks={data().checks}
                  changed={data().revision.changed}
                  threads={data().threads}
                  selected={current()?.id}
                  editable={editable()}
                  hidden={hidden()}
                  toggle={() => setHidden(!hidden())}
                  open={go}
                  check={check}
                  remove={remove}
                  add={() => modal("add")}
                  rubric={() => modal("policy")}
                  warning={policyWarning()}
                />
                <Show when={policyWarning()}>
                  <button
                    type="button"
                    class="policy warning"
                    onClick={() => modal("policy")}
                  >
                    {rev()?.payload.policy_notice
                      ? "Policy files changed"
                      : "Review warnings"}{" "}
                    <Icon name="right" />
                  </button>
                </Show>
                <Explorer
                  snapshot={snapshot()}
                  comparison={compared()}
                  scope={scope()}
                  defer={deferTree()}
                  path={path()}
                  membership={membership()}
                  open={file}
                  bind={(api) => {
                    explorer = api;
                  }}
                  first={(path) => {
                    if (!place()?.target)
                      move({ ...snapshot(), target: { path } }, true, false);
                  }}
                />
              </aside>
              <main>
                <div class="toolbar">
                  <button
                    type="button"
                    class="path cut"
                    title={path()}
                    onClick={() => reveal()}
                  >
                    {path()?.split("/").join(" / ") ?? "Files"}
                  </button>
                  <select
                    aria-label="Revision"
                    title={rev()?.payload.head.commit ?? ""}
                    value={num()}
                    onChange={(e) => switchTo(Number(e.currentTarget.value))}
                  >
                    <For
                      each={Array.from(
                        { length: latest() },
                        (_, i) => latest() - i,
                      )}
                    >
                      {(n) => (
                        <option value={n} selected={n === num()}>
                          r{n}
                          {n === num()
                            ? ` · ${label(rev()?.payload.head.requested)}`
                            : ""}
                        </option>
                      )}
                    </For>
                  </select>
                  vs
                  <select
                    aria-label="Compare with"
                    ref={compare}
                    classList={{ none: !compared() }}
                    value={compareValue()}
                    onChange={(e) => {
                      const value = e.currentTarget.value;
                      comparison(
                        value === "none"
                          ? null
                          : value === "submitted"
                            ? undefined
                            : Number(value),
                      );
                    }}
                  >
                    <option class="none" value="none">
                      None
                    </option>
                    <Show when={rev()?.payload.base}>
                      {(base) => (
                        <option
                          value="submitted"
                          selected={compareValue() === "submitted"}
                        >
                          {label(base().requested)}
                        </option>
                      )}
                    </Show>
                    <For
                      each={Array.from(
                        { length: num() - 1 },
                        (_, i) => num() - i - 1,
                      )}
                    >
                      {(n) => (
                        <option
                          value={n}
                          selected={compareValue() === String(n)}
                        >
                          {n === num() - 1
                            ? "Previous revision"
                            : `Revision ${n}`}
                        </option>
                      )}
                    </For>
                  </select>
                  <div class="spacer" />
                  <Show when={markdown(path())}>
                    <button type="button" onClick={toggleDocument}>
                      {documentMode() ? "Source" : "Rendered"}
                    </button>
                  </Show>
                  <Show when={compared() && !documentMode()}>
                    <div class="segment">
                      <button
                        type="button"
                        aria-pressed={!split()}
                        onClick={() => preserve(() => setSplit(false))}
                      >
                        Unified
                      </button>
                      <button
                        type="button"
                        aria-pressed={split()}
                        onClick={() => preserve(() => setSplit(true))}
                      >
                        Split
                      </button>
                      <button
                        type="button"
                        aria-pressed={changes()}
                        onClick={() => preserve(() => setChanges(!changes()))}
                      >
                        {changes() ? "Whole file" : "Changes only"}
                      </button>
                    </div>
                  </Show>
                  <button
                    type="button"
                    aria-label="Wrap lines"
                    title="Wrap lines"
                    aria-pressed={wrap()}
                    onClick={toggleWrap}
                  >
                    <Icon name="wrap" />
                  </button>
                </div>
                <Show
                  when={
                    previousBase() !== undefined &&
                    place()?.base_revision === num() - 1 &&
                    previousBase() !== (rev()?.payload.base?.commit ?? "")
                  }
                >
                  <div class="banner">The submitted base also changed.</div>
                </Show>
                <Show when={current()?.note}>
                  <div class="note" classList={{ expanded: expanded() }}>
                    <Markdown text={current()?.note ?? ""} />
                    <button
                      type="button"
                      aria-expanded={expanded()}
                      onClick={() => setExpanded(!expanded())}
                    >
                      <Icon name="down" />
                      {expanded() ? "Collapse" : "Expand"}
                    </button>
                  </div>
                </Show>
                <Code
                  place={place() as Place}
                  input={input()}
                  wrap={wrap()}
                  rendered={rendered()}
                  source={setSource}
                  viewer={(v) => {
                    setViewer(v);
                    if (
                      v &&
                      focusNext &&
                      !panel() &&
                      !launcher() &&
                      !document.activeElement?.matches("input,textarea")
                    ) {
                      v.focus();
                      focusNext = false;
                    }
                  }}
                  report={setStatus}
                  mode={setDocumentMode}
                  fail={fail}
                  ready={() => {
                    setReady(true);
                    setPainted(snapshot());
                  }}
                />
              </main>
              <Show when={summary()}>
                <Summary view={data()} close={() => setSummary(false)} />
              </Show>
            </div>
            <footer inert={launcher()}>
              <button type="button" onClick={() => modal("commands")}>
                <kbd>?</kbd> Commands
              </button>
              <comments.Controls />
              <button type="button" onClick={() => step(1)}>
                <kbd>j</kbd> Next
              </button>
              <button
                type="button"
                disabled={!current()}
                onClick={() => {
                  const item = current();
                  if (item) check(item, true, true);
                }}
              >
                <kbd>x</kbd> Check off and next
              </button>
              <button type="button" onClick={() => reveal()}>
                <kbd>e</kbd> Explorer
              </button>
              <span class="cut">
                {status()} · Revision {num()}
              </span>
            </footer>
            <comments.Popup />
            <Switch>
              <Match when={panel() === "policy"}>
                <Policy view={data()} close={closePanel} />
              </Match>
              <Match when={panel() === "respond"}>
                <Respond
                  view={data()}
                  option={choice()}
                  close={closePanel}
                  sent={() => {
                    closePanel();
                    refresh().catch(fail);
                  }}
                />
              </Match>
              <Match when={panel() === "commands"}>
                <Palette commands={commands()} close={closePanel} />
              </Match>
              <Match when={panel() === "add"}>
                <AddItem
                  items={items()}
                  destination={destination()}
                  path={path()}
                  close={closePanel}
                  added={(item) => {
                    closePanel();
                    refresh()
                      .then(() => go(item))
                      .catch(fail);
                  }}
                />
              </Match>
              <Match when={panel() === "line"}>
                <Overlay title="Go to line" close={closePanel}>
                  <form
                    onSubmit={(e) => {
                      e.preventDefault();
                      const dialog = e.currentTarget;
                      const form = new FormData(dialog);
                      const line = Number(form.get("line"));
                      const side =
                        form.get("side") === "base" ? "base" : "head";
                      const v = viewer();
                      if (!v || dialog.inert) return;
                      // Keep commands scoped to this dialog while the row is
                      // being located. Escape or a new view cancels the jump.
                      dialog.inert = true;
                      v.rows
                        .locate(side, line)
                        .then((i) => {
                          if (!dialog.isConnected || viewer() !== v) return;
                          closePanel();
                          if (i === undefined)
                            notify("Line hidden by Changes only.");
                          else v.jump(i, side);
                        })
                        .catch((error) => {
                          if (dialog.isConnected) {
                            dialog.inert = false;
                            fail(error);
                          }
                        });
                    }}
                  >
                    <Show when={viewer()?.rows.page?.base.lines}>
                      <select name="side" aria-label="Line side">
                        <Show when={viewer()?.rows.page?.head.lines}>
                          <option value="head" selected>
                            Head
                          </option>
                        </Show>
                        <option value="base">Base</option>
                      </select>
                    </Show>
                    <input
                      data-first
                      name="line"
                      aria-label="Line number"
                      type="number"
                      min="1"
                      required
                    />
                    <button type="submit" class="btn">
                      Go
                    </button>
                  </form>
                </Overlay>
              </Match>
            </Switch>
          </>
        )}
      </Show>
      <Show when={launcher()}>
        <Launcher
          inbox={inbox()}
          active={review()?.id}
          close={() => setLauncher(false)}
          open={(review_id) => open({ review_id })}
          resolve={(review_id) => act("close_review", { review_id })}
          undo={undo}
        />
      </Show>
      <section class="messages" aria-live="polite">
        <Show when={offline()}>
          <div>{offline()}</div>
        </Show>
        <For each={messages()}>
          {(message) => {
            const dismiss = () =>
              setMessages((items) => items.filter((m) => m !== message));
            return (
              <div>
                <span>{message.text}</span>
                <Show when={message.action}>
                  <button
                    type="button"
                    class="link"
                    onClick={() => {
                      message.run?.();
                      dismiss();
                    }}
                  >
                    {message.action}
                  </button>
                </Show>
                <button type="button" aria-label="Dismiss" onClick={dismiss}>
                  <Icon name="close" />
                </button>
              </div>
            );
          }}
        </For>
      </section>
    </div>
  );
}
