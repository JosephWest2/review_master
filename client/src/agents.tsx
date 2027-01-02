import {
  batch,
  createEffect,
  createMemo,
  createSignal,
  For,
  onCleanup,
  onMount,
  Show,
} from "solid-js";
import {
  by,
  type Comparison,
  called,
  type Interval,
  type Item,
  request,
  type Side,
  type Target,
  transient,
} from "./api";
import type { Command } from "./commands";
import type { ExplorerActions, Filters } from "./Explorer";
import type { Location, Locations } from "./locations";
import { Markdown, type MarkdownEvent } from "./Markdown";
import { Overlay } from "./Overlay";
import type { Marker } from "./viewer/markers";
import type { Page } from "./viewer/rows";
import type { Viewer } from "./viewer/target";
import "./agents.css";

interface Author {
  agent: string;
  session: string;
}
interface Checked {
  path: string;
  side: Side;
  lines: Interval;
  status: "found" | "corrected" | "unverified";
  // Why it is unverified.
  problem?: string;
  reason?: string;
  events?: MarkdownEvent[];
}
interface Note extends Checked {
  body: string;
}
interface Notes extends Author {
  set: string;
  notes: Note[];
}
export interface ShowAction extends Author {
  repo: string;
  seq: number;
  visit: number;
  opening: boolean;
  title?: string;
  title_events?: MarkdownEvent[];
  // The entry of the repository's reading list to open.
  item: string | null;
  // The one that this entry, or the open one, is on.
  list?: string | null;
  // The open entry that the lines are in.
  keeps?: string | null;
  locations: Checked[];
  from: Comparison;
  snapshot: Comparison;
  filter: boolean;
  files: Filters | null;
  // Whether it names a comparison, which can be the one on screen.
  compare: boolean;
}
function entry(p: Checked): Location {
  const target: Target = {
    path: p.path,
    checked: { id: crypto.randomUUID(), side: p.side },
  };
  target[p.side === "base" ? "base_lines" : "lines"] = [p.lines];
  return {
    target,
    status: p.status,
    problem: p.problem,
    reason: p.reason,
    events: p.events,
  };
}
export function same(a: Comparison, b: Comparison) {
  return (
    a.review_id === b.review_id &&
    a.revision === b.revision &&
    a.exploration_id === b.exploration_id &&
    a.base_revision === b.base_revision
  );
}

export function agents(
  snapshot: () => Comparison,
  scope: () => string,
  path: () => string | undefined,
  // The entry of the reading list that is open, and the sides that show the version
  // its lines are from.
  item: () => (Item & { sides: Side[]; list?: string }) | undefined,
  viewer: () => Viewer | undefined,
  source: () => Page | undefined,
  explorer: () => ExplorerActions | undefined,
  locations: Locations,
  stopSearch: () => void,
  // Whether the entry of the action is open then.
  change: (action: ShowAction, target?: Target) => Promise<boolean>,
  fail: (e: unknown) => void,
  focus: () => void,
  // While the person writes, a show waits in a notice of the window. Without a
  // text, the notice of that session goes.
  writing: () => boolean,
  offer: (
    session: string,
    text?: string,
    run?: () => void,
    dismissed?: () => void,
  ) => void,
) {
  const requested = /^#view=(vw_[a-f0-9]{32})$/.exec(location.hash)?.[1];
  const newView = () => `vw_${crypto.randomUUID().replaceAll("-", "")}`;
  let view = requested ?? newView();
  const [epoch, setEpoch] = createSignal<number>();
  const [reconnect, setReconnect] = createSignal(0);
  const [sets, setSets] = createSignal<Notes[]>([]);
  const [shown, setShown] = createSignal(true);
  // The notes at a place, or the list of all sets.
  const [popup, setPopup] = createSignal<
    { set: Notes; note: Note }[] | "sets"
  >();
  const [notice, setNotice] = createSignal<ShowAction>();
  const [hidden, setHidden] = createSignal<string[]>([]);
  let visit = 0,
    ack = 0,
    report = 0,
    scheduled = 0,
    settling = 0,
    active = false;
  let lastContext: string | undefined;
  // The last show of each session, if it did not reach the screen. The agent can
  // ask for its own.
  let notShown: {
    seq: number;
    session: string;
    repo: string;
    show: object & { offered?: boolean };
    // Of a reading list, which waits in a review for as long as that is open.
    list?: ShowAction;
  }[] = [];
  const kept = "rvw.lists";
  // Those that still wait come back after a reload.
  function keepLists() {
    const lists = notShown.filter((n) => n.show.offered && n.list);
    try {
      sessionStorage.setItem(kept, JSON.stringify(lists.map((n) => n.list)));
    } catch {
      // Storage can be full. They last until the reload.
    }
  }
  const valid = () => !!(snapshot().review_id || snapshot().exploration_id);
  // An owner navigation ends the visit even if reports coalesce on a round
  // trip. Queued shows can change the comparison within the same visit.
  function navigate(next: Comparison) {
    if (!valid() || same(snapshot(), next)) return;
    visit++;
    lastContext = undefined;
  }
  function context() {
    const open = item();
    return {
      snapshot: snapshot(),
      file: path() ?? null,
      note: open?.note ?? null,
      entry: open && {
        id: open.id,
        list_id: open.list,
        path: open.target.path,
        lines: open.target.lines,
        base_lines: open.target.base_lines,
        sides: open.sides,
      },
      files: explorer()?.filters() ?? {},
      visible: null,
      target: null,
      selection: null,
      // Another project hears nothing of it.
      not_shown: notShown
        .filter(({ repo }) => repo === scope())
        .map(({ session, show }) => ({ session, show })),
    };
  }
  function cancel() {
    clearTimeout(scheduled);
    clearTimeout(settling);
    scheduled = settling = 0;
  }
  let reports = new AbortController();
  let registering = !!requested;
  let registrationPending = false;
  let failures = 0;
  let retryRegistration = 0;
  let failedSnapshot: Comparison | undefined;
  function abandon() {
    // Retire the failed launch. A later manual open in this tab gets a
    // fresh handle, independent of the abandoned queue and its close.
    request("viewer_close", { view, opening: !report }).catch(() => {});
    view = newView();
    failedSnapshot = snapshot();
    registering = false;
  }
  let missed = false;
  let pendingActivity = false;
  async function send(force = false) {
    cancel();
    if (retryRegistration || snapshot() === failedSnapshot) return;
    if (registering && registrationPending) {
      // One registration attempt at a time, even if a poll or another
      // render asks for a report before this one returns.
      missed = true;
      return;
    }
    const used = active;
    active = false;
    const { signal } = reports;
    if (signal.aborted || !valid()) return;
    const current = {
      ...context(),
      ...viewer()?.context(() => {
        if (!settling) schedule();
      }),
    };
    const writes = writing();
    const key = JSON.stringify([current, writes]);
    if (!force && lastContext === key) return;
    missed = false;
    // A newer report can reach the daemon before an active one. Carry
    // that activity forward until the latest report succeeds.
    pendingActivity ||= used;
    lastContext = key;
    const data = {
      view,
      visit,
      ack,
      report: ++report,
      context: current,
      writing: writes,
      active: pendingActivity,
    };
    registrationPending = registering;
    try {
      await request("viewer_state", data, signal);
      if (registering && missed) schedule();
      registering = false;
      if (report === data.report) pendingActivity = false;
    } catch (error) {
      if (report === data.report && !signal.aborted) {
        registrationPending = false;
        lastContext = undefined;
        if (registering) {
          // Retry with live context, including any intervening reader choice.
          if (transient(error) && failures < 3) {
            retryRegistration = window.setTimeout(
              () => {
                retryRegistration = 0;
                flush();
              },
              250 * 2 ** failures++,
            );
          } else {
            abandon();
            fail(error);
          }
          return;
        }
        missed = true;
      }
      throw error;
    }
  }
  function flush() {
    send().catch(() => {});
  }
  function schedule() {
    if (!scheduled) scheduled = window.setTimeout(flush, 32);
  }
  // Sample the renderer once input settles. Movement must never push back
  // file, filter or focus changes, or the immediate acknowledgements below.
  function settle() {
    if (scheduled) return;
    clearTimeout(settling);
    settling = window.setTimeout(flush, 100);
  }
  createEffect(() => {
    context();
    viewer();
    writing();
    if (valid()) schedule();
  });
  onMount(() => {
    const controller = new AbortController();
    const { signal } = controller;
    for (const event of [
      "pointerdown",
      "pointerup",
      "pointermove",
      "keydown",
      "wheel",
      "focus",
      "input",
      "scroll",
      "resize",
    ]) {
      window.addEventListener(
        event,
        (e) => {
          if (event === "focus" && e.target !== window) return;
          if (event !== "scroll" && event !== "resize") active = true;
          // Explicitly using this window can change routing even on the same line.
          if (event === "focus" || event === "pointerdown")
            lastContext = undefined;
          if (event === "focus" || event === "pointerup") schedule();
          else settle();
        },
        { capture: true, signal },
      );
    }
    window.addEventListener(
      "blur",
      () => {
        active = false;
        pendingActivity = false;
      },
      { signal },
    );
    const close = () => {
      reports.abort();
      registrationPending = false;
      clearTimeout(retryRegistration);
      retryRegistration = 0;
      cancel();
      active = pendingActivity = missed = false;
      lastContext = undefined;
      request("viewer_close", { view }).catch(() => {});
    };
    window.addEventListener("pagehide", close, { signal });
    window.addEventListener(
      "storage",
      (event) => {
        if (event.key === "rvw.browser") {
          lastContext = undefined;
          schedule();
        }
      },
      { signal },
    );
    window.addEventListener(
      "pageshow",
      () => {
        if (reports.signal.aborted) reports = new AbortController();
        schedule();
      },
      { signal },
    );
    onCleanup(() => {
      controller.abort();
      close();
    });
  });
  // The reader may choose a file before the opening command arrives or retries.
  let openingJumpCancelled = false;
  function cancelOpeningJump() {
    openingJumpCancelled = true;
  }
  // Says whether the reader let it come.
  async function show(action: ShowAction) {
    if (action.visit !== visit || !same(snapshot(), action.from)) return false;
    const list = action.locations.map(entry);
    const single =
      list.length === 1 && !action.title && list[0].status !== "unverified";
    if ((single || action.item) && action.opening && openingJumpCancelled)
      return false;
    const named = action.compare && !action.opening;
    if (single || named || action.item || !same(snapshot(), action.snapshot)) {
      const target = single ? list[0].target : undefined;
      const came = await change(action, target);
      if (!came || action.visit !== visit || !same(action.snapshot, snapshot()))
        return false;
    }
    batch(() => {
      if (action.filter) explorer()?.patch(action.files);
      if (list.length || action.item) {
        stopSearch();
        if (single || action.item) locations.show();
        else
          locations.show({
            snapshot: snapshot(),
            title: action.title || "Locations",
            titleEvents: action.title_events,
            // The name of a session that was made up says nothing.
            by:
              called(action.session) === action.session
                ? by(action)
                : called(action.agent),
            locations: list,
          });
      }
      // The lines of an open entry need no word. Any other place says who opened it.
      const quiet = single && !!item() && !list[0].reason?.trim();
      setNotice(
        !quiet && (single || !(list.length || action.item))
          ? action
          : undefined,
      );
    });
    return true;
  }
  // The person can go there from wherever they are by then.
  function wait(action: ShowAction, title: string | undefined, at: string[]) {
    const { seq, session, agent, filter } = action;
    const what =
      title ||
      (at.length === 1 && at[0]) ||
      (at.length && `${at.length} places`) ||
      (filter ? "a choice of files" : "another comparison");
    const ends = () => {
      for (const n of notShown) if (n.seq === seq) delete n.show.offered;
      keepLists();
      schedule();
    };
    async function go() {
      ends();
      const from = snapshot();
      const now = { ...action, visit, from, opening: false, keeps: null };
      if (await show(now)) notShown = notShown.filter((n) => n.seq !== seq);
      schedule();
    }
    const run = () => void go().catch(fail);
    offer(session, `${called(agent)} wants to show ${what}`, run, ends);
  }
  function missedShow(action: ShowAction, at: string[], waits: boolean) {
    const { seq, session, repo, agent, title } = action;
    const show = { agent, title, locations: at, offered: waits || undefined };
    const list = action.item ? action : undefined;
    notShown.push({ seq, session, repo, show, list });
    if (waits) wait(action, title, at);
  }
  onMount(() => {
    let lists: ShowAction[] = [];
    try {
      lists = JSON.parse(sessionStorage.getItem(kept) ?? "[]");
    } catch {
      sessionStorage.removeItem(kept);
    }
    // This page numbers its own from 1 again.
    for (const [i, list] of lists.entries())
      missedShow({ ...list, seq: -1 - i }, [], true);
  });
  async function receive(
    action: ShowAction | undefined,
    version: number,
    retry: boolean,
    registered: boolean,
  ) {
    if (registered && registering) {
      registering = false;
      missed ||= !!retryRegistration;
      clearTimeout(retryRegistration);
      retryRegistration = 0;
    }
    if (action && action.seq > ack) {
      const { seq, session, locations } = action;
      const at = locations.map(({ path, lines }) => `${path}:${lines[0]}`);
      const moves =
        at.length ||
        action.item ||
        action.filter ||
        !same(snapshot(), action.snapshot);
      // The repository's list is outside the review that the person reads.
      const busy = () => writing() || !!(action.item && snapshot().review_id);
      offer(session);
      const came = !(moves && busy()) && (await show(action));
      const waits = !came && busy();
      // Of those that no longer wait, the last few are enough.
      notShown = notShown.filter(
        (n, i, { length }) =>
          n.session !== session && (n.show.offered || length - i < 20),
      );
      if (!came) missedShow(action, at, waits);
      keepLists();
      ack = seq;
    }
    if (retry) setReconnect((n) => n + 1);
    setEpoch(version);
    if (action || retry || !registered) await send(true);
    // An ordinary report can fail while the event stream stays healthy.
    // Retry live state on the next poll, respecting any quiet period.
    else if (missed && !scheduled && !settling) flush();
  }
  createEffect(() => {
    const shot = snapshot();
    const version = epoch();
    reconnect();
    if (!valid() || version === undefined) return;
    const stop = new AbortController();
    onCleanup(() => stop.abort());
    request<Notes[]>("viewer_notes", { snapshot: shot }, stop.signal)
      .then((data) => {
        if (
          !stop.signal.aborted &&
          JSON.stringify(data) !== JSON.stringify(sets())
        ) {
          setSets(data);
          const open = popup();
          if (!open || (open === "sets" && data.length)) return;
          setPopup();
          // What opened the list can be gone with the notes.
          if (document.activeElement === document.body) focus();
        }
      })
      .catch((e) => {
        if (!stop.signal.aborted) fail(e);
      });
  });
  createEffect(() => {
    snapshot();
    setNotice();
    setSets([]);
    setHidden([]);
  });
  // What was open for the place that the reader leaves. An amendment, or
  // another layout of the same place, does not come through here.
  function leave() {
    setPopup();
    setNotice((previous) =>
      previous?.locations.length ? undefined : previous,
    );
  }
  const notes = createMemo(() =>
    sets().flatMap((set) =>
      hidden().includes(set.set)
        ? []
        : set.notes.map((note) => ({ set, note })),
    ),
  );
  const marks = createMemo<Marker[]>(() => {
    if (!shown()) return [];
    const page = source();
    const here = notes().filter(
      ({ note }) =>
        note.status !== "unverified" &&
        (note.path === page?.path || note.path === page?.previous),
    );
    return here.map(({ set, note }) => ({
      side: note.side,
      line: note.lines[0],
      kind: "annotation",
      title: `${by(set)} · ${set.set} · ${note.body.split("\n")[0]}`,
      open: (row, stripLines) => {
        const data = viewer()?.rows.data.get(row);
        setPopup(
          here.filter(
            ({ note: n }) =>
              (stripLines?.[n.side] ?? data?.[n.side]?.line) === n.lines[0],
          ),
        );
      },
    }));
  });
  function toggle() {
    setShown(!shown());
    setPopup();
  }
  function showSet(set: Notes) {
    stopSearch();
    locations.show({
      snapshot: snapshot(),
      title: set.set,
      by: by(set),
      locations: set.notes.map((n) => ({ ...entry(n), reason: n.body })),
    });
    setPopup();
  }
  const count = (n: number) => `${n} ${n === 1 ? "note" : "notes"}`;
  const hides = (set: Notes) => hidden().includes(set.set);
  function toggleSet({ set }: Notes) {
    setHidden((previous) =>
      previous.includes(set)
        ? previous.filter((name) => name !== set)
        : [...previous, set],
    );
  }
  function commands(): Command[] {
    return [
      { id: "annotations", run: toggle },
      ...sets().flatMap((set) => [
        {
          name: `Step through annotations · ${set.set} · ${by(set)}`,
          run: () => showSet(set),
        },
        {
          name: `${hides(set) ? "Show" : "Hide"} annotations · ${set.set}`,
          run: () => toggleSet(set),
        },
      ]),
    ];
  }
  const Controls = () => (
    <Show when={sets().length}>
      <button
        type="button"
        title={`From ${[...new Set(sets().map(by))].join(", ")}`}
        onClick={() => setPopup("sets")}
      >
        Annotations · {sets().flatMap((set) => set.notes).length}
        {!shown() && " hidden"}
      </button>
      <Show
        when={
          shown() && notes().some(({ note }) => note.status === "unverified")
        }
      >
        <button
          type="button"
          onClick={() =>
            setPopup(notes().filter(({ note }) => note.status === "unverified"))
          }
        >
          Unverified notes
        </button>
      </Show>
    </Show>
  );
  const Banner = () => (
    <Show when={notice()}>
      {(action) => (
        <div class="agentBanner bar">
          <span>
            {called(action().agent)}
            {!action().locations.length
              ? " · View updated"
              : action().locations[0].reason?.trim()
                ? ""
                : " opened this"}
          </span>
          <Markdown
            text={action().locations[0]?.reason ?? ""}
            events={action().locations[0]?.events}
          />
          <button
            type="button"
            aria-label="Dismiss agent update"
            onClick={() => setNotice()}
          >
            ×
          </button>
        </div>
      )}
    </Show>
  );
  const places = () => {
    const open = popup();
    return open === "sets" ? [] : (open ?? []);
  };
  const Popup = () => (
    <Show when={popup()}>
      {(opened) => (
        <Overlay
          class="annotationBox"
          title="Annotations"
          close={() => setPopup()}
        >
          <Show when={opened() === "sets"}>
            <For each={sets()}>
              {(set) => (
                <section>
                  <b>{by(set)}</b>
                  <Markdown atOnce text={set.set} />
                  <small>{count(set.notes.length)}</small>
                  <div class="flex">
                    <button
                      type="button"
                      class="link"
                      onClick={() => showSet(set)}
                    >
                      Step through set
                    </button>
                    <Show when={shown()}>
                      <button
                        type="button"
                        class="link"
                        onClick={() => toggleSet(set)}
                      >
                        {hides(set) ? "Show" : "Hide"}
                      </button>
                    </Show>
                  </div>
                </section>
              )}
            </For>
            <section>
              <button type="button" class="btn" onClick={toggle}>
                {shown() ? "Hide all" : "Show all"}
              </button>
            </section>
          </Show>
          <For each={places()}>
            {({ set, note }) => (
              <section>
                <b>{[by(set), note.problem].filter(Boolean).join(" · ")}</b>
                <Markdown atOnce text={set.set} />
                <small>
                  {note.path} · {note.side} · {note.lines.join("–")}
                </small>
                <Markdown atOnce text={note.body} />
                <button type="button" class="link" onClick={() => showSet(set)}>
                  Step through set
                </button>
              </section>
            )}
          </For>
        </Overlay>
      )}
    </Show>
  );
  return {
    get view() {
      return view;
    },
    epoch,
    requested,
    abandon,
    navigate,
    leave,
    cancelOpeningJump,
    receive,
    marks,
    commands,
    Controls,
    Popup,
    Banner,
    open: () => !!popup(),
  };
}
export type ViewerSession = ReturnType<typeof agents>;
