import {
  createEffect,
  createMemo,
  createSignal,
  on,
  onCleanup,
  Show,
  untrack,
} from "solid-js";
import { type Comparison, request, type View } from "../api";
import type { Command } from "../commands";
import type { Workspace } from "../explore";
import type { Marker } from "../viewer/markers";
import type { FileInfo } from "../viewer/rows";
import type { Viewer } from "../viewer/target";
import { Blurb } from "./Blurb";
import {
  type Anchor,
  commentTarget,
  peekAnchor,
  post,
  reply,
  resolve,
  type Thread,
} from "./model";
import "./feedback.css";

interface Draft {
  destination: Comparison;
  anchor: Anchor;
  thread?: string;
  push?: boolean;
}
interface Open extends Draft {
  rect?: DOMRect;
}
function key(d: Draft) {
  return JSON.stringify([
    d.destination.review_id,
    d.destination.revision,
    ...(d.destination.exploration_id ? [d.destination.exploration_id] : []),
    d.thread ?? d.anchor,
  ]);
}

export function feedback(
  view: () => Workspace | undefined,
  snapshot: () => Comparison,
  viewer: () => Viewer | undefined,
  source: () => FileInfo | undefined,
  active: () => boolean,
  refresh: () => Promise<void>,
  fail: (error: unknown) => void,
  visitBase: (path: string, lines: [number, number]) => void,
) {
  const [open, setOpen] = createSignal<Open>();
  const [push, setPush] = createSignal(false);
  const [pending, setPending] = createSignal(false);
  const [menu, setMenu] = createSignal(false);
  const [drafts, setDrafts] = createSignal<
    Record<string, Draft & { body: string }>
  >(JSON.parse(sessionStorage.getItem("rvw.drafts") ?? "{}"));
  const [seen, setSeen] = createSignal<Record<string, number>>(
    JSON.parse(sessionStorage.getItem("rvw.seen") ?? "{}"),
  );
  // Keep the editor out of the marker update path. A keystroke writes
  // its tab-local draft. Closing the box refreshes the markers once.
  let saved = drafts();
  const destination = (): Comparison => ({
    review_id: snapshot().review_id,
    revision: snapshot().revision,
    exploration_id: snapshot().exploration_id,
  });
  const hold = () => !!view()?.entry?.hold_comments;
  const count = () => view()?.held_comments ?? 0;
  const threads = () => view()?.threads ?? [];
  const current = () => threads().find((t) => t.id === open()?.thread);
  const canPublish = () =>
    view()?.entry?.review.status !== "withdrawn" && count() > 0;
  const unread = (t: Thread) =>
    t.comments.some((c, i) => c.by === "agent" && i >= (seen()[t.id] ?? 0));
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
  function save(d: Draft, body: string, pushing = push()) {
    const next = { ...saved };
    if (body || pushing)
      next[key(d)] = {
        destination: d.destination,
        anchor: d.anchor,
        thread: d.thread,
        push: pushing,
        body,
      };
    else delete next[key(d)];
    saved = next;
    try {
      sessionStorage.setItem("rvw.drafts", JSON.stringify(next));
    } catch {
      fail("Drafts will only last until reload.");
    }
  }
  function close(focus = true) {
    setMenu(false);
    setDrafts(saved);
    setOpen(undefined);
    if (focus) viewer()?.focus();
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
  function show(d: Draft, row?: number) {
    setMenu(false);
    setDrafts(saved);
    setPush(!!d.push);
    setOpen({
      ...d,
      rect: row === undefined ? undefined : viewer()?.rect(row),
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
  function create(anchor: Anchor, row?: number, push = false) {
    let dest = destination();
    const previous = snapshot().base_revision;
    // When comparing two revisions the left pane is the older head.
    if (anchor?.side === "base" && previous) {
      dest = { review_id: dest.review_id, revision: previous };
      anchor = { ...anchor, side: "head" };
    }
    const draft = { destination: dest, anchor, push };
    show(saved[key(draft)] ?? draft, row);
  }
  async function comment(push = false) {
    const v = viewer();
    if (!v) return;
    const selection = v.selected();
    try {
      const excerpt = peekAnchor();
      if (excerpt) return create(excerpt, undefined, push);
      const result = commentTarget(v, selection);
      if (!(result instanceof Promise)) {
        // Only c resumes a selection or reply just because it starts here.
        // p targets the code, leaving other drafts on the line alone.
        const draftsHere = marks().filter(
          (m) =>
            m.localDraft &&
            m.side === result.anchor?.side &&
            m.line === result.anchor.lines?.[0],
        );
        if (!push && draftsHere.length === 1) draftsHere[0].open(result.row);
        else create(result.anchor, result.row, push);
        return;
      }
      const { anchor, row } = await result;
      // The selection may have been cleared or replaced while loading.
      if (
        viewer() === v &&
        v.selected() === selection &&
        !open() &&
        !document.querySelector("dialog[open]")
      )
        create(anchor, row, push);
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
  function discussion(t: Thread, row?: number) {
    show(
      { destination: destination(), anchor: t.anchor.data, thread: t.id },
      row,
    );
  }
  function next() {
    const list = threads();
    const t =
      list[(list.findIndex((t) => t.id === open()?.thread) + 1) % list.length];
    if (!t) return;
    const anchor = t.anchor.data;
    if (!t.outdated && anchor?.side === "base" && anchor.lines)
      visitBase(anchor.path, anchor.lines);
    discussion(t);
  }
  async function update(action: Promise<unknown>) {
    try {
      await action;
      await refresh();
    } catch (e) {
      fail(e);
    }
  }
  async function send(d: Open, body: string) {
    const pushing = push();
    if (pending() || (!pushing && !body.trim())) return;
    setPending(true);
    try {
      const result = d.thread
        ? await reply(d.thread, body)
        : await post(d.destination, d.anchor, body, pushing, previousPane(d));
      if (saved[key(d)]?.body === body) {
        save(d, "", false);
        setDrafts(saved);
      }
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
        setOpen({ ...d, thread: result.thread_id, push: false });
      }
    } catch (e) {
      fail(e);
    } finally {
      setPending(false);
    }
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

  const marks = createMemo(() => {
    const v = viewer(),
      page = v?.rows.page;
    if (!v || !page) return [];
    const { base_revision, revision, review_id } = snapshot();
    const matches = (anchor: Anchor) =>
      anchor?.path === page.path || anchor?.path === page.previous;
    const result: (Marker & { localDraft?: boolean })[] = [];
    function append(t: Thread, left = false) {
      const a = t.anchor.data;
      if (t.outdated || !a?.lines || !matches(a)) return;
      const side = a.side ?? "head";
      if (
        left
          ? side !== "head"
          : side === "base" && (!page?.comparison || !!base_revision)
      )
        return;
      const last = t.comments.at(-1);
      const draft =
        drafts()[key({ destination: destination(), thread: t.id, anchor: a })];
      result.push({
        side: left ? "base" : side,
        line: a.lines[0],
        kind:
          draft || last?.draft
            ? "draft"
            : t.state === "resolved"
              ? "resolved"
              : "comment",
        localDraft: !!draft,
        unread: unread(t),
        title: draft
          ? `Draft reply · ${draft.body.split("\n")[0]}`
          : `${last?.draft ? "Held" : last?.push ? "Push" : t.state} · ${last?.session ?? "You"} · ${last?.body.split("\n")[0]}`,
        open: (row) => discussion(t, row),
      });
    }
    for (const d of Object.values(drafts())) {
      const a = d.anchor;
      if (
        d.destination.review_id !== review_id ||
        d.thread ||
        !a?.lines ||
        !matches(a)
      )
        continue;
      const left = previousPane(d);
      if (
        !left &&
        (d.destination.exploration_id !== snapshot().exploration_id ||
          d.destination.revision !== revision ||
          (a.side === "base" && (!page?.comparison || !!base_revision)))
      )
        continue;
      result.push({
        side: left ? "base" : a.side,
        line: a.lines[0],
        kind: "draft",
        localDraft: true,
        title: `Draft${d.push ? " push" : ""} · ${d.body.split("\n")[0]}`,
        open: (row) => show(d, row),
      });
    }
    for (const t of threads()) append(t);
    if (base_revision) for (const t of before()) append(t, true);
    return result;
  });

  function atTarget() {
    const v = viewer(),
      t = v?.target();
    if (!v || !t) return;
    const mark = marks().find(
      (m) => m.line === t.cell.line && m.side === t.side,
    );
    if (mark) mark.open(t.row);
    else fail("No comment on this line.");
  }
  const commands = (): Command[] => [
    { name: "Feedback", run: () => setMenu(true) },
    {
      name: "Keep draft and close",
      key: "Escape",
      enabled: !!open(),
      run: () => close(),
    },
    {
      name: "Post comment, push or reply",
      key: "Ctrl-Enter",
      enabled: active() && !!open(),
      run: () => {
        const d = open();
        if (d) send(d, saved[key(d)]?.body ?? "");
      },
    },
    {
      name: "Comment on target",
      key: "c",
      enabled: active() && !!viewer(),
      run: () => comment(),
    },
    {
      name: "Push target to agent",
      key: "p",
      enabled: active() && !!viewer(),
      run: () => comment(true),
    },
    { name: "Comment on file", enabled: active() && !!source(), run: file },
    {
      name: "Comment on review",
      enabled: active() && !!view()?.entry,
      run: () => create(null),
    },
    {
      name: "Open thread or draft at target",
      enabled: !!marks().length,
      run: atTarget,
    },
    { name: "Next thread", enabled: !!threads().length, run: next },
    {
      name: hold()
        ? "Send future comments immediately"
        : "Hold until I publish",
      enabled: active() && !!view()?.entry,
      run: toggle,
    },
    { name: "Publish held comments", enabled: canPublish(), run: publish },
    {
      name: "Resolve thread",
      enabled:
        active() &&
        !!current()?.comments.some((c) => !c.draft) &&
        current()?.state !== "resolved",
      run: () => changeState(true),
    },
    {
      name: "Reopen thread",
      enabled:
        active() &&
        !!current()?.comments.some((c) => !c.draft) &&
        current()?.state !== "open",
      run: () => changeState(false),
    },
  ];
  const Controls = () => (
    <>
      <button
        type="button"
        disabled={!active() || !viewer()}
        onClick={() => comment()}
      >
        <kbd>c</kbd> Comment
      </button>
      <button
        type="button"
        class="feedbackButton"
        classList={{ warning: hold() || threads().some(unread) }}
        aria-expanded={menu()}
        onClick={() => setMenu(!menu())}
      >
        Feedback{hold() ? " · Holding" : ""}
        {count() ? ` · ${count()} held` : ""}
      </button>
      <Show when={menu()}>
        <div class="feedbackMenu">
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
          <Show when={threads().length}>
            <button type="button" onClick={next}>
              Read threads · {threads().length}
            </button>
          </Show>
          <Show when={canPublish()}>
            <button type="button" class="btn primary" onClick={publish}>
              Publish held comments ({count()})
            </button>
          </Show>
          <Show when={!threads().length && !active() && !count()}>
            No comments
          </Show>
        </div>
      </Show>
    </>
  );
  const Popup = () => (
    <Show when={open()} keyed>
      {(d) => (
        <Blurb
          anchor={
            d.anchor && previousPane(d)
              ? { ...d.anchor, side: "base" }
              : d.anchor
          }
          rect={d.rect}
          thread={current()}
          pending={pending()}
          active={active()}
          hold={hold()}
          canPush={!!d.anchor?.lines && !d.thread}
          push={push()}
          togglePush={(value, body) => {
            setPush(value);
            save(d, body);
          }}
          next={threads().length > (d.thread ? 1 : 0) ? next : undefined}
          draft={untrack(() => drafts()[key(d)]?.body ?? "")}
          change={(body) => save(d, body)}
          send={(body) => send(d, body)}
          state={changeState}
          close={() => close()}
        />
      )}
    </Show>
  );
  return {
    marks,
    commands,
    Controls,
    Popup,
    close,
    visible: () => menu() || !!open(),
  };
}
