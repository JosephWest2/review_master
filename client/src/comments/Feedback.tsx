import {
  createEffect,
  createMemo,
  createSignal,
  Index,
  on,
  onCleanup,
  Show,
  untrack,
} from "solid-js";
import { opens } from "../active";
import {
  type Comparison,
  called,
  type Interval,
  OwnerError,
  request,
  type Side,
  type View,
} from "../api";
import { openRows } from "../Code";
import { type Command, control, desktop, pressed } from "../commands";
import { listening } from "../events";
import type { Workspace } from "../explore";
import { Icon } from "../Icon";
import { listRow, rowsInView } from "../look";
import { fades } from "../motion";
import { Keys } from "../Overlay";
import type { Second } from "../Second";
import { byTurn, type Marker } from "../viewer/markers";
import { type Page, query } from "../viewer/rows";
import type { Viewer } from "../viewer/target";
import { Blurb } from "./Blurb";
import {
  type Anchor,
  commentTarget,
  describe,
  edit,
  heldAt,
  moved,
  outsideReview,
  place,
  post,
  reply,
  resolve,
  standing,
  type Thread,
  unsaved,
} from "./model";
import { Sign } from "./Sign";
import "./feedback.css";

interface Draft {
  destination: Comparison;
  anchor: Anchor;
  thread?: string;
  push?: boolean;
  // The text of the held comment that this changes.
  held?: string;
}
interface Open extends Draft {
  rect?: DOMRect;
  // Where the box was opened. A draft's code can be at another line here.
  now?: Anchor;
  gone?: boolean;
  // The file of the discussion is not there to open.
  alone?: boolean;
  // Opened from the left pane, which shows the previous revision.
  left?: boolean;
}
// The end of a longer selection is on another line.
function columnsOf({ lines, columns }: NonNullable<Anchor>): Marker["columns"] {
  if (!columns || lines?.[0] === lines?.[1]) return columns;
  return [columns[0]];
}
// A comment keeps the snapshot it was written on, and a reply its discussion.
function key(d: Draft) {
  if (d.thread) return d.thread;
  return JSON.stringify([
    d.destination.review_id,
    d.destination.revision,
    ...(d.destination.exploration_id ? [d.destination.exploration_id] : []),
    d.anchor,
  ]);
}
interface Saved extends Draft {
  body: string;
  // What was sent of it and has no answer yet. Sent again with the key, it is there once.
  sent?: { key: string; body: string; push: boolean };
}
type Drafts = Record<string, Saved>;
// The desktop app has one window, whose drafts outlast it. A tab has its own.
export const storage = desktop ? localStorage : sessionStorage;
// The page of an earlier build kept those of the window like those of a tab. They must
// not come back once they are discarded here.
function keep(drafts: Drafts) {
  storage.setItem("rvw.drafts", JSON.stringify(drafts));
  if (desktop) sessionStorage.removeItem("rvw.drafts");
}
// Replies had a key for each snapshot, so a discussion can have several.
function stored(): Drafts {
  const all: Drafts = {};
  const read = (from: Storage): Drafts => {
    try {
      return JSON.parse(from.getItem("rvw.drafts") ?? "{}");
    } catch {
      from.removeItem("rvw.drafts");
      return {};
    }
  };
  const old = { ...read(sessionStorage), ...read(storage) };
  for (const d of Object.values(old)) {
    try {
      const other = all[key(d)];
      const body = [other?.body, d.body].filter(Boolean).join("\n\n");
      all[key(d)] = { ...d, body };
    } catch {
      // Not a draft. The others can still be read.
    }
  }
  try {
    if (desktop && sessionStorage.getItem("rvw.drafts")) keep(all);
  } catch {
    // Storage can be full. They stay where they are.
  }
  return all;
}

export function feedback(
  view: () => Workspace | undefined,
  snapshot: () => Comparison,
  viewer: () => Viewer | undefined,
  source: () => Page | undefined,
  active: () => boolean,
  refresh: () => Promise<void>,
  fail: (error: unknown) => void,
  visit: (
    at: Comparison,
    anchor: NonNullable<Anchor>,
    show: () => void,
  ) => void,
  second: Second,
) {
  const [open, setOpen] = createSignal<Open>();
  const [push, setPush] = createSignal(false);
  const [pending, setPending] = createSignal(false);
  const [menu, setMenu] = createSignal(false);
  const [drafts, setDrafts] = createSignal(stored());
  const [seen, setSeen] = createSignal<Record<string, number>>(
    JSON.parse(sessionStorage.getItem("rvw.seen") ?? "{}"),
  );
  // Keep the editor out of the marker update path. A keystroke writes
  // its tab-local draft. Closing the box refreshes the markers once.
  let saved = drafts();
  const destination = (at = snapshot()): Comparison => ({
    review_id: at.review_id,
    revision: at.revision,
    exploration_id: at.exploration_id,
  });
  const hold = () => !!view()?.entry?.hold_comments;
  const count = () => view()?.held_comments ?? 0;
  const threads = () => view()?.threads ?? [];
  const current = () => {
    const d = open();
    const t = threads().find((t) => t.id === d?.thread);
    // The anchor still matches there, whatever became of it since.
    return t && d?.left
      ? { ...t, outdated: false, anchor: { ...t.anchor, data: d.anchor } }
      : t;
  };
  const canPublish = () =>
    view()?.entry?.review.status !== "withdrawn" && count() > 0;
  const unread = (t: Thread) =>
    t.comments.some((c, i) => c.by === "agent" && i >= (seen()[t.id] ?? 0));
  // Whether an agent's wait covers a push made in this window. Each poll answers it
  // anew, so what shows it goes by the result. An agent that keeps listening waits
  // again after each turn, so one that was heard counts until the box closes.
  const heard = createMemo<boolean | undefined>((before) => {
    const v = view();
    const now = listening()?.some(([watch, name]) =>
      v?.entry
        ? (watch === "review" && name === v.entry.review.id) ||
          (watch === "session" && name === v.entry.review.session)
        : watch === "repo" && name === v?.repo,
    );
    return now === false && open() && before ? true : now;
  });
  const stands = (t: Thread) =>
    standing(t, { heard: heard(), ended: !active() });
  const [before, setBefore] = createSignal<Thread[]>([]);
  createEffect(() => {
    const { review_id, base_revision: revision } = snapshot();
    view();
    if (!revision) {
      setBefore([]);
      return;
    }
    let alive = true;
    request<View>("get_review", { review_id, revision })
      .then((v) => {
        if (alive) setBefore(v.threads);
      })
      .catch(fail);
    onCleanup(() => {
      alive = false;
    });
  });
  createEffect(on(snapshot, () => setBefore([])));
  function store(next: Drafts) {
    saved = next;
    try {
      keep(next);
    } catch {
      fail("Drafts will only last until reload.");
    }
  }
  function save(d: Draft, body: string, pushing = push()) {
    const next = { ...saved };
    if ((body && body !== d.held) || pushing)
      next[key(d)] = {
        destination: d.destination,
        anchor: d.anchor,
        thread: d.thread,
        push: pushing,
        held: d.held,
        body,
        sent: saved[key(d)]?.sent,
      };
    else delete next[key(d)];
    store(next);
  }
  function remember(d: Draft, sent: Saved["sent"]) {
    const draft = saved[key(d)];
    if (draft) store({ ...saved, [key(d)]: { ...draft, sent } });
  }
  // It was not saved. Without a clear answer it can be there.
  function refused(d: Draft, e: unknown) {
    if (
      e instanceof OwnerError &&
      e.status < 500 &&
      ![401, 408].includes(e.status)
    )
      remember(d, undefined);
  }
  let prior: Element | null;
  // Whether the box that is open is about code in the second pane.
  let inSecond = false;
  function close(focus = true) {
    const restore = focus && menu() ? prior : null;
    setMenu(false);
    if (!restore?.closest(".blurb")) {
      setDrafts(saved);
      setOpen(undefined);
    }
    if (focus) {
      if (restore instanceof HTMLElement && restore.isConnected)
        restore.focus({ preventScroll: true });
      else ((inSecond && second.viewer()) || viewer())?.focus();
    }
    inSecond = false;
  }
  // The box and the list, each without the other.
  function closeBox() {
    setDrafts(saved);
    setOpen(undefined);
    if (!menu()) close();
  }
  function closeMenu() {
    setMenu(false);
    if (prior instanceof HTMLElement && prior.isConnected)
      prior.focus({ preventScroll: true });
    else if (!open()) close();
  }
  createEffect(() => {
    if (!menu()) return;
    const outside = (e: PointerEvent) => {
      if (
        e.target instanceof Element &&
        !e.target.closest(".feedbackMenu,.feedbackButton")
      )
        setMenu(false);
    };
    document.addEventListener("pointerdown", outside, true);
    onCleanup(() => document.removeEventListener("pointerdown", outside, true));
  });
  createEffect(on(snapshot, () => close(false)));
  createEffect(() => {
    const t = current();
    if (t && t.comments.length !== seen()[t.id]) {
      const next = { ...seen(), [t.id]: t.comments.length };
      setSeen(next);
      sessionStorage.setItem("rvw.seen", JSON.stringify(next));
    }
  });
  function show(d: Omit<Open, "rect">, row?: number, v = viewer()) {
    inSecond = !!v && v === second.viewer();
    setMenu(false);
    setDrafts(saved);
    setPush(!!d.push);
    setOpen({
      ...d,
      rect: row === undefined ? undefined : v?.rect(row),
    });
  }
  function previousPane(d: Draft) {
    const previous = snapshot().base_revision;
    return (
      !!previous &&
      !d.destination.exploration_id &&
      d.destination.revision === previous &&
      d.anchor?.side === "head"
    );
  }
  // Whether the draft was written on the snapshot on screen, on a side it shows.
  const native = (d: Draft) => {
    const { base_revision, revision, exploration_id } = snapshot();
    return (
      d.destination.exploration_id === exploration_id &&
      d.destination.revision === revision &&
      (d.anchor?.side !== "base" || base_revision === undefined)
    );
  };
  // The other drafts of this review or repository, and where their code is here.
  const [places, setPlaces] = createSignal<
    Record<string, { anchor?: Anchor; gone?: boolean } | null>
  >({});
  createEffect(on(snapshot, () => setPlaces({})));
  const [again, setAgain] = createSignal(0);
  createEffect(() => {
    const at = snapshot();
    view();
    const away = Object.values(drafts()).filter(
      (d) =>
        !d.thread && d.destination.review_id === at.review_id && !native(d),
    );
    if (!away.length) {
      setPlaces({});
      return;
    }
    again();
    let retry: number;
    const stop = new AbortController();
    const found = (at: (i: number) => ReturnType<typeof places>[string]) => {
      if (!stop.signal.aborted)
        setPlaces(Object.fromEntries(away.map((d, i) => [key(d), at(i)])));
    };
    const asked = away.map((d) => ({ ...d.destination, anchor: d.anchor }));
    request<ReturnType<typeof places>[string][]>(
      "place_drafts",
      { ...at, drafts: asked },
      stop.signal,
    )
      .then((all) => found((i) => all[i]))
      .catch(() => {
        // Their text can still be read.
        found(() => ({ gone: true }));
        if (!stop.signal.aborted)
          retry = window.setTimeout(() => setAgain((n) => n + 1), 5000);
      });
    // Each lookup that fails would otherwise add a timer of its own.
    onCleanup(() => {
      stop.abort();
      clearTimeout(retry);
    });
  });
  // Where the code of a comment draft is on screen. The left pane can show the
  // revision it was written on, and the other side can have the code too.
  function spots(d: Draft): Anchor[] {
    if (d.thread || d.destination.review_id !== snapshot().review_id) return [];
    const at = places()[key(d)];
    const found = at && !at.gone ? [at.anchor ?? null] : [];
    if (native(d)) return [d.anchor];
    if (d.anchor && previousPane(d))
      return [{ ...d.anchor, side: "base" }, ...found];
    return found;
  }
  // The others have no line to be marked on.
  const isLost = (d: Draft) => !!places()[key(d)]?.gone && !spots(d).length;
  const lost = createMemo(() => Object.values(drafts()).filter(isLost));
  // Those of this window for the review or repository on screen.
  const unsent = createMemo(() =>
    Object.values(drafts()).filter((d) =>
      d.thread
        ? threads().some((t) => t.id === d.thread)
        : spots(d).length ||
          isLost(d) ||
          // Their places are still being looked up.
          (d.destination.review_id &&
            d.destination.review_id === snapshot().review_id),
    ),
  );
  // Those that need the person come first. The order is that of the moment the
  // list opened, so that a reply moves no row away from under the hand. Only one that
  // is no longer resolved gets a new place, because it can be folded away.
  const ranks = createMemo<Record<string, number>>((old) => {
    const now = threads().map((t) => {
      const { rank } = standing(t);
      const was = old[t.id] ?? 3;
      return [t.id, menu() && (was !== 2 || rank === 2) ? was : rank];
    });
    return { ...old, ...Object.fromEntries(now) };
  }, {});
  const [folded, setFolded] = createSignal(true);
  const settled = (t: Thread) => ranks()[t.id] === 2;
  // New ones come at the end.
  const rank = (t: Thread) => ranks()[t.id];
  const rows = createMemo<({ id: string; draft: Drafts[string] } | Thread)[]>(
    () => [
      ...unsent().map((draft, i) => ({ id: `draft-${i}`, draft })),
      ...threads()
        .filter((t) => !folded() || !settled(t))
        .sort((a, b) => rank(a) - rank(b)),
    ],
  );
  function pick(row: ReturnType<typeof rows>[number]) {
    if (!("draft" in row)) return select(row);
    const { draft } = row;
    const thread = threads().find((t) => t.id === draft.thread);
    if (thread) return select(thread);
    const at = spots(draft)[0];
    if (!at) return resume(draft);
    close(false);
    visit(snapshot(), at, () =>
      resume(
        draft,
        at.lines
          ? viewer()?.rows.loaded(at.side ?? "head", at.lines[0])
          : undefined,
        at,
      ),
    );
  }
  function openDraft(d: Draft) {
    if (!d.anchor) return;
    close(false);
    const { lines, side } = d.anchor;
    visit(d.destination, d.anchor, () =>
      resume(
        d,
        lines ? viewer()?.rows.loaded(side ?? "head", lines[0]) : undefined,
      ),
    );
  }
  // The old side of a renamed file can go by either name.
  const named = (a: Anchor) =>
    describe(
      a?.side === "base" && onPage(a)
        ? { ...a, path: source()?.path ?? a.path }
        : a,
    );
  const same = (a: Anchor, b: Anchor) =>
    named(a) === named(b) && (a?.side ?? "head") === (b?.side ?? "head");
  // The draft that was opened last. The key goes on to the next one there.
  let latest: string | undefined;
  // Both panes show the same snapshot.
  function create(at: Anchor, row?: number, push = false, v = viewer()) {
    let dest = destination();
    let anchor = at;
    const previous = snapshot().base_revision;
    // When comparing two revisions the left pane is the older head.
    if (anchor?.side === "base" && previous) {
      dest = { review_id: dest.review_id, revision: previous };
      anchor = { ...anchor, side: "head" };
    }
    const draft = { destination: dest, anchor, push };
    const others = Object.values(saved).filter((d) =>
      spots(d).some((a) => same(a, at)),
    );
    const turn = others.findIndex((d) => key(d) === latest) + 1;
    const found = saved[key(draft)] ?? others[turn % others.length];
    resume(found ?? draft, row, at, v);
  }
  function resume(d: Draft, row?: number, now?: Anchor, v = viewer()) {
    latest = key(d);
    show({ ...d, now, gone: !now && places()[key(d)]?.gone }, row, v);
  }
  async function comment(push = false, button = false) {
    const v = second.reading(button) ?? (button ? second.viewer() : undefined);
    if (!v) return;
    const selection = v.marked();
    try {
      const result = commentTarget(v, button);
      if (!(result instanceof Promise)) {
        // Only c resumes a selection or reply just because it starts here.
        // p targets the code, leaving other drafts on the line alone.
        const draftsHere = draftsOn(result.anchor, v);
        if (!push && draftsHere.length === 1) draftsHere[0](result.row);
        else create(result.anchor, result.row, push, v);
        return;
      }
      const { anchor, row } = await result;
      // The selection may have been cleared or replaced while loading.
      if (
        [viewer(), second.viewer()].includes(v) &&
        v.marked() === selection &&
        !open() &&
        !document.querySelector("dialog[open]")
      )
        create(anchor, row, push, v);
    } catch (e) {
      fail(e);
    }
  }
  function file() {
    const page = source();
    if (page)
      create(
        page.after
          ? { path: page.path, side: "head" }
          : { path: page.previous ?? page.path, side: "base" },
      );
  }
  // A discussion opens with the comment that the person still holds there.
  function held(t: Thread) {
    const draft = saved[t.id];
    if (draft) return draft.held;
    return active()
      ? t.comments.filter((c) => c.draft).at(-1)?.body
      : undefined;
  }
  function discussion(
    t: Thread,
    row?: number,
    left = false,
    alone = false,
    v = viewer(),
  ) {
    show(
      {
        destination: destination(),
        anchor: place(t),
        thread: t.id,
        held: held(t),
        left,
        alone,
      },
      row,
      v,
    );
  }
  function next() {
    const list = threads();
    const t =
      list[(list.findIndex((t) => t.id === open()?.thread) + 1) % list.length];
    if (!t) return;
    select(t);
  }
  function original(t: Thread): Comparison | undefined {
    const { review_id, revision, exploration_id } = snapshot();
    if (
      review_id &&
      t.revision &&
      (revision !== t.revision ||
        exploration_id ||
        snapshot().base_revision !== undefined)
    )
      return { review_id, revision: t.revision };
    const saved = t.original.data?.exploration_id;
    if (!review_id && saved && saved !== exploration_id)
      return { exploration_id: saved };
  }
  function openOriginal() {
    const t = current();
    const at = t?.original.data && original(t);
    return t && at ? () => select(t, at) : undefined;
  }
  function select(t: Thread, at?: Comparison) {
    const a = (at || t.outdated ? t.original : t.anchor).data;
    if (!a) return discussion(t);
    if (at || !t.outdated) return go(t, a, at);
    // Its lines are gone. The rest of its file can still be here.
    const here = snapshot();
    const from = open();
    const still = () => snapshot() === here && open() === from;
    openRows(
      query(here, { path: a.path }, { layout: "unified", changes_only: false }),
    ).ready.then(
      (page) => {
        if (!still()) return;
        const own = a.side ?? "head";
        const side = page[own].lines ? own : page.after ? "head" : "base";
        const last = page[side].lines;
        const line = a.lines && last && Math.min(a.lines[0], last);
        const lines: Interval | undefined = line ? [line, line] : undefined;
        go(t, { path: a.path, side, lines });
      },
      () => still() && discussion(t, undefined, false, true),
    );
  }
  function go(t: Thread, a: NonNullable<Anchor>, at?: Comparison) {
    close(false);
    const here = snapshot();
    // The submitted base may be hidden or replaced by a previous revision.
    const submitted =
      a.side === "base" &&
      here.review_id &&
      !here.exploration_id &&
      here.base_revision !== undefined;
    visit(at ?? (submitted ? destination() : here), a, () => {
      const found = threads().find((row) => row.id === t.id);
      if (found)
        discussion(
          found,
          a.lines && !found.outdated
            ? viewer()?.rows.loaded(a.side ?? "head", a.lines[0])
            : undefined,
        );
    });
  }
  async function update(action: Promise<unknown>) {
    try {
      await action;
      await refresh();
    } catch (e) {
      fail(e);
    }
  }
  async function send(d: Open, body: string, discard = false) {
    const pushing = push();
    if (pending() || (!discard && !pushing && !body.trim())) return;
    setPending(true);
    try {
      const { review_id, exploration_id } = d.destination;
      // Such a comment can wait until all files are listed.
      if (!d.thread && !discard && exploration_id) {
        const last = saved[key(d)]?.sent;
        const again = last?.body === body && last.push === pushing;
        const id = again ? last.key : crypto.randomUUID();
        save(d, body, pushing);
        remember(d, { key: id, body, push: pushing });
      }
      const result = !d.thread
        ? await post(
            d.destination,
            d.anchor,
            body,
            pushing,
            previousPane(d),
            saved[key(d)]?.sent?.key,
          )
        : d.held !== undefined && heldAt(current(), d.held) >= 0
          ? await edit(review_id, d.thread, d.held, discard ? undefined : body)
          : await reply(d.thread, body);
      const sent = discard || saved[key(d)]?.body === body;
      if (sent) {
        save(d, "", false);
        setDrafts(saved);
      } else remember(d, undefined);
      // The draft can have been opened again from Comments meanwhile.
      const now = open();
      if (now && now !== d && sent && key(now) === key(d)) close();
      if (open() === d && !pushing) close();
      try {
        await refresh();
      } catch (e) {
        if (open() === d) close();
        throw e;
      }
      // A push invites a live answer. Keep the discussion beside the code
      // only if the reader hasn't moved on while it was being sent.
      if (pushing && open() === d) {
        if (!result || !threads().some((t) => t.id === result.thread_id))
          return close();
        setPush(false);
        setOpen({
          ...d,
          destination: destination(),
          thread: result.thread_id,
          push: false,
          now: undefined,
          gone: false,
          left: previousPane(d),
        });
      }
    } catch (e) {
      refused(d, e);
      fail(e);
    } finally {
      setPending(false);
    }
  }
  // The page was closed or reloaded before the answer.
  for (const d of Object.values(saved)) {
    const { sent } = d;
    if (!sent) continue;
    post(d.destination, d.anchor, sent.body, sent.push, false, sent.key)
      .then(() => {
        const now = saved[key(d)];
        if (now?.sent?.key !== sent.key) return;
        // Whoever wrote on meanwhile keeps that.
        if (now.body !== sent.body) return remember(d, undefined);
        const at = open();
        save(d, "", false);
        setDrafts(saved);
        if (at && key(at) === key(d)) close(false);
      })
      .then(refresh)
      .catch((e) => {
        refused(d, e);
        fail(e);
      });
  }
  const changeState = (resolved: boolean) => {
    const t = current();
    if (t) update(resolve(t.id, resolved));
  };
  const toggle = () =>
    update(
      request("hold_comments", {
        review_id: snapshot().review_id,
        hold: !hold(),
      }),
    );
  const publish = () =>
    update(request("publish", { review_id: snapshot().review_id }));

  const onPage = (anchor: Anchor, page = source()) =>
    !!anchor && [page?.path, page?.previous].includes(anchor.path);
  function openOn(page: Page) {
    const line = (t: Thread) => t.anchor.data?.lines?.[0] ?? 0;
    const all = threads()
      .filter(
        (t) =>
          t.state !== "resolved" && !t.outdated && onPage(t.anchor.data, page),
      )
      .sort((a, b) => line(a) - line(b));
    return { count: all.length, open: () => all[0] && select(all[0]) };
  }
  // The marks of the file in a pane.
  function marksOf(page?: Page, v?: Viewer) {
    if (!page) return [];
    const { base_revision } = snapshot();
    const result: (Marker & { localDraft?: boolean })[] = [];
    function append(t: Thread, left = false) {
      const a = t.anchor.data;
      if (t.outdated || !a?.lines || !onPage(a, page)) return;
      const side = a.side ?? "head";
      if (
        left
          ? side !== "head"
          : side === "base" && (!page?.comparison || !!base_revision)
      )
        return;
      const last = t.comments.at(-1);
      const draft = drafts()[t.id];
      const { kind, text, rank } = stands(t);
      result.push({
        side: left ? "base" : side,
        line: a.lines[0],
        columns: columnsOf(a),
        kind: draft ? "draft" : kind,
        rank: draft ? undefined : rank,
        id: t.id,
        localDraft: !!draft,
        unread: unread(t),
        title: draft
          ? `${draft.held === undefined ? "Draft reply" : "Draft"} · ${draft.body.split("\n")[0]}`
          : `${text} · ${last?.session ? called(last.session) : "You"} · ${last?.body.split("\n")[0]}`,
        open: (row) => discussion(t, row, left, false, v),
      });
    }
    for (const d of Object.values(drafts())) {
      // Beside comments on the line of both sides, the draft comes first.
      const all = spots(d);
      const a = v?.rows.input.layout === "split" ? all[0] : all.at(-1);
      if (!a?.lines || !onPage(a, page)) continue;
      if (a.side === "base" && !page.comparison) continue;
      result.push({
        side: a.side ?? "head",
        line: a.lines[0],
        columns: columnsOf(a),
        kind: "draft",
        id: key(d),
        localDraft: true,
        title: `Draft${d.push ? " push" : ""} · ${d.body.split("\n")[0]}`,
        open: (row) => resume(d, row, a, v),
      });
    }
    for (const t of threads()) append(t);
    if (base_revision) for (const t of before()) append(t, true);
    return result.sort(byTurn);
  }
  const marks = createMemo(() => marksOf(source(), viewer()));
  const secondMarks = createMemo(() =>
    marksOf(second.page(), second.viewer()).filter(
      (mark) => mark.side === second.shown()?.side,
    ),
  );

  // What opens each draft that starts on this line, replies included.
  function draftsOn(at: Anchor, v: Viewer) {
    const beside = v === second.viewer();
    const page = beside ? second.page() : source();
    const starts = (side?: Side, line?: number) =>
      side === at?.side && line === at?.lines?.[0];
    const replies = (beside ? secondMarks : marks)().filter(
      (m) => m.localDraft && drafts()[m.id ?? ""]?.thread,
    );
    return [
      ...Object.values(drafts()).flatMap((d) => {
        const a = spots(d).find(
          (a) => onPage(a, page) && starts(a?.side, a?.lines?.[0]),
        );
        return a ? [(row?: number) => resume(d, row, a, v)] : [];
      }),
      ...replies.filter((m) => starts(m.side, m.line)).map((m) => m.open),
    ];
  }

  // New only has no line left to point at in a file without new lines.
  const emptied = () =>
    !viewer() && source()?.total === 0 && !source()?.head.lines;
  function atTarget() {
    const v = second.aimed();
    const t = v?.target();
    if (!t && emptied()) return marks()[0]?.open(0);
    if (!v || !t) return;
    const here = v === second.viewer() ? secondMarks() : marks();
    const on = (side: Side, lines: number[]) =>
      here.find((m) => m.side === side && lines.includes(m.line));
    const mark = on(t.side, [t.cell.line]) ?? on("base", v.oldLines(t.row));
    if (mark) mark.open(t.row);
    else fail("No comment on this line.");
  }
  const [selected, setSelected] = createSignal(0);
  const [start, setStart] = createSignal(0);
  // Seven visible rows and a small margin on either side.
  const height = () => listRow(62);
  let list!: HTMLDivElement;
  const { scroll } = rowsInView(
    () => list,
    height,
    (row) => setStart(Math.max(0, row - 2)),
    selected,
    () => choose(0),
  );
  // Scrolling takes the choice along, so that Enter opens a row in view.
  function scrolled() {
    const first = list.scrollTop / height();
    const end = first + list.clientHeight / height();
    setSelected((i) =>
      Math.max(Math.round(first), Math.min(i, Math.round(end) - 1)),
    );
    scroll();
  }
  // The choice stays on its row when another one comes in above it.
  createEffect(
    on(rows, (now, before) => {
      const row = before?.[selected()];
      const at = now.findIndex((r) => r.id === row?.id);
      if (menu() && at >= 0 && at !== selected()) choose(at - selected());
    }),
  );
  function toggleMenu() {
    if (menu()) return closeMenu();
    prior = document.activeElement;
    setDrafts(saved);
    setSelected(0);
    setFolded(true);
    setMenu(true);
    // This is a new list, at its top.
    scroll();
    list.focus({ preventScroll: true });
  }
  function unfold() {
    const first = rows().length;
    setFolded(false);
    choose(first - selected());
    list.focus({ preventScroll: true });
  }
  const listKey = control(
    {
      choose_next: () => choose(1),
      choose_previous: () => choose(-1),
      open: () => pick(rows()[selected()]),
    },
    () => !!rows()[selected()],
  );
  // The keys that scroll a page go through the list, from anywhere in its menu.
  function pageKey(e: KeyboardEvent) {
    const step = { Home: -Infinity, End: Infinity, PageUp: -6, PageDown: 6 }[
      pressed(e)
    ];
    if (!step || e.defaultPrevented) return;
    e.preventDefault();
    choose(step);
    list.focus({ preventScroll: true });
  }
  function choose(step: number) {
    const i = Math.max(0, Math.min(rows().length - 1, selected() + step));
    setSelected(i);
    const top = i * height();
    if (top < list.scrollTop) list.scrollTop = top;
    else if (top + height() > list.scrollTop + list.clientHeight)
      list.scrollTop = top + height() - list.clientHeight;
  }
  const commands = (): Command[] => [
    { id: "feedback", run: toggleMenu },
    {
      id: "post",
      enabled: active() && !!open(),
      run: () => {
        const d = open();
        if (d) send(d, saved[key(d)]?.body ?? "");
      },
    },
    {
      id: "comment",
      enabled: active() && !!second.reading(),
      run: () => comment(),
    },
    {
      id: "push",
      enabled: active() && !!second.reading(),
      run: () => comment(true),
    },
    { id: "comment_file", enabled: active() && !!source(), run: file },
    {
      id: "comment_review",
      enabled: active() && !!view()?.entry,
      run: () => create(null),
    },
    {
      id: "open_thread",
      enabled:
        !!(marks().length + secondMarks().length) && (!!viewer() || emptied()),
      run: atTarget,
    },
    { id: "next_thread", enabled: !!threads().length, run: next },
    {
      id: "hold",
      name: hold()
        ? "Send future comments immediately"
        : "Hold until I publish",
      enabled: active() && !!view()?.entry,
      run: toggle,
    },
    { id: "publish", enabled: canPublish(), run: publish },
    {
      id: "resolve",
      enabled:
        active() &&
        !!current()?.comments.some((c) => !c.draft) &&
        current()?.state !== "resolved",
      run: () => changeState(true),
    },
    {
      id: "reopen",
      enabled:
        active() &&
        !!current()?.comments.some((c) => !c.draft) &&
        current()?.state !== "open",
      run: () => changeState(false),
    },
  ];
  // In a rendered document there is no line to comment on. `instead` leads to one.
  const Controls = (props: { instead?: () => void }) => (
    <button
      type="button"
      disabled={!props.instead && (!active() || !(viewer() ?? second.viewer()))}
      onClick={() =>
        props.instead && !second.reading(true)
          ? props.instead()
          : comment(false, true)
      }
    >
      <Keys id="comment" first />
      Comment
    </button>
  );
  // How far the button ends from the right edge, for the menu under it.
  const [edge, setEdge] = createSignal(0);
  let opener!: HTMLButtonElement;
  const says = () =>
    [
      hold() && "Holding",
      count() && `${count()} held`,
      lost().length &&
        `${lost().length} outdated ${lost().length > 1 ? "drafts" : "draft"}`,
    ]
      .filter(Boolean)
      .join(" · ");
  const Toggle = () => (
    <button
      type="button"
      class="feedbackButton"
      ref={opener}
      classList={{ warning: hold() || threads().some(unread) }}
      aria-label={["Comments", says()].filter(Boolean).join(" · ")}
      title="Comments"
      aria-expanded={menu()}
      onClick={() => {
        toggleMenu();
        // Not every browser gives a button that is clicked the focus.
        prior = opener;
      }}
    >
      <Icon name="feedback" />
      <span class="word">Comments{says() ? " ·" : ""}</span>
      <Show when={says()}>
        <span class="says cut">{says()}</span>
      </Show>
    </button>
  );
  const Menu = () => {
    createEffect(() => {
      if (!menu()) return;
      const place = () =>
        setEdge(innerWidth - opener.getBoundingClientRect().right);
      place();
      const moves = new ResizeObserver(place);
      for (const el of [opener, opener.parentElement])
        if (el) moves.observe(el);
      onCleanup(() => moves.disconnect());
    });
    return (
      <Show when={menu()}>
        <div
          class="feedbackMenu"
          data-area="comments"
          style={{ "--edge-room": `${edge()}px` }}
          ref={(menu) => {
            fades(menu);
            opens(menu, closeMenu, { scrolls: ".feedbackRows" });
            menu.addEventListener("keydown", pageKey);
          }}
        >
          <div class="feedbackHeading">
            <b>Comments · {unsent().length + threads().length}</b>
            <small>
              <Keys id="choose_previous" first />
              <Keys id="choose_next" first />
              Choose · <Keys id="open" first />
              Open · <Keys id="close" />
              Close
            </small>
          </div>
          <div
            class="feedbackRows"
            role="listbox"
            aria-label="Comments"
            tabindex="0"
            style={{ "--row-height": `${height()}px` }}
            ref={list}
            aria-activedescendant={rows()[selected()]?.id}
            onKeyDown={listKey}
            onScroll={scrolled}
          >
            <div style={{ height: `${rows().length * height()}px` }}>
              <Index each={rows().slice(start(), start() + 12)}>
                {(row, i) => {
                  // A draft reads as a discussion, where its code is now.
                  const t = createMemo((): Thread => {
                    const at = row();
                    if (!("draft" in at)) return at;
                    const { draft } = at;
                    const { body, push } = draft;
                    const thread = threads().find((t) => t.id === draft.thread);
                    const anchor = thread
                      ? place(thread)
                      : (spots(draft)[0] ?? draft.anchor);
                    const outdated = thread?.outdated ?? isLost(draft);
                    return {
                      ...unsaved(anchor, body, !!push),
                      id: at.id,
                      outdated,
                    };
                  });
                  const first = () => t().comments[0];
                  const sign = createMemo(() => {
                    const at = row();
                    if (!("draft" in at)) return stands(t());
                    const text = at.draft.push ? "Draft · push" : "Draft";
                    return { kind: "draft" as const, text, rank: 1 };
                  });
                  const label = () => describe(place(t()));
                  return (
                    <button
                      type="button"
                      role="option"
                      tabindex="-1"
                      id={t().id}
                      aria-selected={selected() === start() + i}
                      classList={{
                        current: selected() === start() + i,
                      }}
                      style={{
                        height: `${height()}px`,
                        top: `${(start() + i) * height()}px`,
                      }}
                      onClick={() => pick(row())}
                    >
                      <Sign kind={sign().kind} />
                      <small title={label()}>
                        {t().outdated
                          ? "Outdated · "
                          : moved(t())
                            ? "Moved · "
                            : outsideReview(t())
                              ? "Outside the review · "
                              : ""}
                        <span class="cut" dir="rtl">
                          <bdi dir="ltr">{label()}</bdi>
                        </span>
                      </small>
                      <strong
                        class="cut"
                        classList={{ [sign().kind]: true }}
                        title={sign().text}
                      >
                        {sign().text}
                      </strong>
                      <div class="cut">
                        {first().body.trim() || t().original.quote}
                      </div>
                    </button>
                  );
                }}
              </Index>
            </div>
            <Show when={!rows().length}>
              <div class="hint">
                {threads().length ? "No open comments" : "No comments"}
              </div>
            </Show>
          </div>
          <Show when={folded() && threads().filter(settled).length}>
            {(count) => (
              <button
                type="button"
                ref={(button) =>
                  onCleanup(() => {
                    if (menu() && button === document.activeElement)
                      list.focus({ preventScroll: true });
                  })
                }
                onClick={unfold}
              >
                Resolved ({count()})
              </button>
            )}
          </Show>
          <Show when={active()}>
            <button type="button" onClick={file} disabled={!source()}>
              Comment on file
            </button>
            <Show when={view()?.entry}>
              <button type="button" onClick={() => create(null)}>
                Comment on review
              </button>
              <label>
                <input
                  type="checkbox"
                  checked={hold()}
                  onChange={(e) => {
                    e.currentTarget.checked = hold();
                    toggle();
                  }}
                />{" "}
                Hold until I publish
              </label>
            </Show>
          </Show>
          <Show when={canPublish()}>
            <button type="button" class="btn primary" onClick={publish}>
              Publish held comments ({count()})
            </button>
          </Show>
        </div>
      </Show>
    );
  };
  const Popup = () => (
    <Show when={open()} keyed>
      {(d) => (
        <Blurb
          anchor={
            d.anchor && d.left
              ? { ...d.anchor, side: "base" }
              : (d.now ?? d.anchor)
          }
          lost={d.gone}
          alone={d.alone}
          rect={d.rect}
          thread={current()}
          original={d.gone ? () => openDraft(d) : openOriginal()}
          pending={pending()}
          lists={!!view()?.revision.payload.head.partial}
          active={active()}
          ended={active() ? undefined : view()?.entry?.review.status}
          hold={hold()}
          canPush={!!d.anchor?.lines && !d.thread}
          push={push()}
          stands={stands(
            current() ?? unsaved(d.anchor, "", push(), hold() && !push()),
          )}
          togglePush={(value, body) => {
            setPush(value);
            save(d, body);
          }}
          next={threads().length > (d.thread ? 1 : 0) ? next : undefined}
          held={d.held}
          draft={untrack(() => drafts()[key(d)]?.body ?? d.held ?? "")}
          change={(body) => save(d, body)}
          send={(body) => send(d, body)}
          discard={() => send(d, "", true)}
          state={changeState}
          close={closeBox}
        />
      )}
    </Show>
  );
  return {
    marks,
    secondMarks,
    openOn,
    commands,
    Controls,
    Toggle,
    Menu,
    Popup,
    close,
    unsent: () => unsent().length,
    list: toggleMenu,
    visible: () => menu() || !!open(),
    writing: () => !!open() && active(),
  };
}
