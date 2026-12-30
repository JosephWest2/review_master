import {
  createEffect,
  createMemo,
  createSignal,
  For,
  on,
  onCleanup,
  Show,
} from "solid-js";
import { opens } from "./active";
import { type Comparison, type Revision, request } from "./api";
import { choice } from "./commands";
import { Icon } from "./Icon";
import { fades } from "./motion";

type Choice = string | number | null;
const objectId = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/i;
function label(name?: Choice, shorten = true) {
  if (typeof name === "number") return `Revision ${name}`;
  if (name === "WORKTREE") return "Working tree";
  if (!name) return "None";
  return shorten && objectId.test(name)
    ? name.slice(0, 8)
    : name.replace(/^refs\/(heads|remotes|tags)\//, "");
}

export function Selectors(props: {
  snapshot: Comparison;
  payload: Revision["payload"];
  git: boolean;
  base?: string;
  // The comparison that is on its way, or the one on screen.
  shown?: string;
  busy: boolean;
  bind: (open: () => void) => void;
  choose: (selection: { at?: string; compare?: string | null }) => void;
  focus: () => void;
  // Whether earlier revisions are among the choices.
  revisions: boolean;
  revision: (n: number) => void;
}) {
  const [picker, setPicker] = createSignal<"at" | "compare">();
  const [text, setText] = createSignal("");
  const [refs, setRefs] = createSignal<string[]>([]);
  const [error, setError] = createSignal("");
  const [cursor, setCursor] = createSignal<Choice>();
  const [left, setLeft] = createSignal(0),
    [top, setTop] = createSignal(0);
  let button!: HTMLButtonElement;
  let list!: HTMLDivElement;
  const head = () => {
    const { requested, live } = props.payload.head;
    return requested === "WORKTREE" && !live
      ? "Saved working tree"
      : label(requested);
  };
  type Commit = { id?: string; summary?: string; requested: string };
  type Details = { head?: Commit; base?: Commit; checkout?: string };
  const [details, setDetails] = createSignal<Details>();
  const [target, setTarget] = createSignal<HTMLElement | undefined>(undefined, {
    equals: false,
  });
  createEffect(() => {
    const el = target();
    const snapshot = props.snapshot;
    setDetails();
    if (!el || picker()) return;
    el.dataset.tip = "";
    const stop = new AbortController();
    const timer = setTimeout(() => {
      request<Details>("refs", { ...snapshot, details: true }, stop.signal)
        .then((data) => {
          if (!stop.signal.aborted) setDetails(data);
        })
        .catch(() => {}); // The snapshot alone still identifies the side.
    }, 150);
    onCleanup(() => {
      delete el.dataset.tip;
      clearTimeout(timer);
      stop.abort();
    });
  });
  type On = Event & { currentTarget: HTMLElement };
  const show = (e: On) => point(e.currentTarget);
  function point(el: HTMLElement) {
    const box = el.getBoundingClientRect();
    el.style.setProperty("--tip-x", `${box.left}px`);
    el.style.setProperty("--tip-y", `${box.bottom + 5}px`);
    setTarget(el);
  }
  function hide(e: On) {
    if (target() !== e.currentTarget) return;
    // The focus left. The pointer can still rest on a picker.
    const pointed = document.querySelector<HTMLElement>(
      "button.selector[aria-expanded]:hover",
    );
    if (pointed) point(pointed);
    else setTarget();
  }
  // The picker with the keyboard focus gets its tip back from the pointer.
  function leave(e: On) {
    const focused = e.currentTarget.parentElement?.querySelector<HTMLElement>(
      "button.selector:focus-visible",
    );
    if (!focused) hide(e);
    else if (focused !== target()) point(focused);
  }
  function tip(side: "head" | "base") {
    const first = side === "head";
    const earlier = !first && props.snapshot.base_revision;
    const shot = earlier ? null : props.payload[side];
    const name = first
      ? [head(), props.payload.head.branch].filter(Boolean).join(" · ")
      : label(props.base);
    if (!first && !props.base) return "No comparison.";
    const role = first ? "Reading (new side)" : "Compared against (old side)";
    const info = details()?.[side];
    const id = info?.id ?? shot?.commit;
    const lines = [`${role} · ${name}`];
    if (earlier && info?.requested === "WORKTREE")
      lines.push("Saved working tree");
    if (shot?.compare === "merge_base")
      lines.push(
        `Using the merge base with ${shot.requested_commit?.slice(0, 8)}`,
      );
    if (id) {
      lines.push([id.slice(0, 8), info?.summary].filter(Boolean).join(" · "));
      if (id === details()?.checkout)
        lines.push("Commit checked out in the working tree");
      else if (shot?.live && details()?.checkout)
        lines.push("The working tree has moved to a different commit");
    }
    return lines.join("\n");
  }
  const selected = createMemo<Choice | undefined>(() => {
    // The current refs may differ from those at capture. Older snapshots
    // and expressions without a corresponding ref retain their literal name.
    if (picker() === "compare") {
      if (!props.base) return null;
      return (
        props.snapshot.base_revision ??
        props.payload.base?.requested_ref ??
        props.base
      );
    }
    if (picker() === "at") {
      const { requested, requested_ref, live } = props.payload.head;
      if (requested !== "WORKTREE" || live) return requested_ref ?? requested;
    }
  });
  // Prepared once, because a repository can have tens of thousands.
  const named = createMemo(() =>
    refs().map((ref) => ({ ref, name: label(ref, false).toLowerCase() })),
  );
  const choices = createMemo<Choice[]>(() => {
    const typed = text().trim();
    const query = typed.toLowerCase();
    const active = selected();
    // Enter takes the highlighted row, so the best one comes first: the exact
    // name, where a tag wins over a branch as in Git, and then its beginning.
    const ranked: Choice[][] = [[], [], [], [], []];
    const most = 200;
    let room = most;
    function add(name: Choice, full = label(name, false).toLowerCase()) {
      const at = full.indexOf(query);
      if (at < 0) return;
      const ref = typeof name === "string" && name !== "WORKTREE";
      // To Git the name of a remote alone is its main branch.
      if (name === `refs/remotes/${typed}/HEAD`) ranked[2].push(name);
      else if (full !== query) {
        const rows = ranked[at ? 4 : 3];
        if (ref && rows.length >= most) return;
        // The start of a commit's ID names it, and no other part.
        if (!at || !objectId.test(full)) rows.push(name);
      } else if (ref && label(name, false) !== typed) ranked[2].push(name);
      else ranked[ref && name.startsWith("refs/tags/") ? 0 : 1].push(name);
    }
    if (picker() === "compare") add(null);
    // Keep a matching selection visible even beyond the branch result limit.
    if (active != null) add(active);
    if (active !== "WORKTREE") add("WORKTREE");
    for (const { ref, name } of named())
      if (ref !== active && (query || ref.startsWith("refs/heads/")))
        add(ref, name);
    if (picker() === "compare" && props.revisions)
      for (let n = (props.snapshot.revision ?? 0) - 1; n > 0; n--)
        if (n !== active) add(n);
    // Only the refs can be too many to list.
    const shown = ranked.map((names) =>
      names.filter(
        (name) =>
          typeof name !== "string" || !name.startsWith("refs/") || room-- > 0,
      ),
    );
    if (!typed) return shown.flat();
    // Git can know the text too, as a commit or as a ref that has not arrived.
    // A whole ID is always the commit, whatever a ref is called.
    const exact = [...shown[0], ...shown[1]];
    const sent = query === "head" ? "HEAD" : typed;
    if (
      objectId.test(typed)
        ? !exact.includes(typed)
        : !exact.length && sent !== active
    ) {
      const first = !refs().length || /^(@|HEAD|[0-9a-f]{7,64})$/.test(sent);
      // "origin/main" is not meant to find "merge-origin/main".
      const place = first ? 0 : typed.includes("/") ? 4 : 5;
      shown.splice(place, 0, [sent]);
    }
    return shown.flat();
  });
  // Labels of more than one row, such as a local branch "origin/main" beside
  // the remote one. Those rows say which they are.
  const shared = createMemo(() => {
    const labels = choices().map((name) => label(name));
    return new Set(labels.filter((name, i) => labels.indexOf(name) !== i));
  });
  const rowLabel = (name: Choice) =>
    typeof name === "string" && shared().has(label(name))
      ? name.replace(/^refs\//, "")
      : label(name);
  const index = createMemo(() => {
    // Refs can arrive between keystrokes and move earlier revisions down.
    const start = text().trim() ? undefined : selected();
    const current = cursor() === undefined ? start : cursor();
    return current === undefined ? 0 : Math.max(0, choices().indexOf(current));
  });
  function revealChoice() {
    if (!picker() || !choices().length) return;
    list.children[index()]?.scrollIntoView({ block: "nearest" });
  }
  createEffect(revealChoice);
  function open(side: "at" | "compare", target: HTMLElement) {
    if (picker() === side) {
      setPicker();
      return;
    }
    const box = target.getBoundingClientRect();
    setLeft(box.left);
    setTop(box.bottom + 4);
    setText("");
    setCursor();
    setRefs([]);
    setError("");
    setPicker(side);
  }
  props.bind(() => open("compare", button));
  createEffect(
    on(picker, (side) => {
      if (!side) return;
      // Refs belong to this opening, even if the next menu uses the same snapshot.
      const stop = new AbortController();
      request<string[]>("refs", props.snapshot, stop.signal)
        .then((names) => {
          if (stop.signal.aborted) return;
          // No ref can have this name. It ends a list that is not complete.
          const some = names.at(-1) === "refs/tags/..";
          setRefs(some ? names.slice(0, -1) : names);
          if (some)
            setError(
              "There are too many names. Only the local branches are listed.",
            );
        })
        .catch((e) => {
          if (!stop.signal.aborted) setError(e.message);
        });
      onCleanup(() => stop.abort());
    }),
  );
  createEffect(() => {
    if (!picker()) return;
    const outside = (event: PointerEvent) => {
      if (
        event.target instanceof Element &&
        !event.target.closest(".picker,button.selector")
      )
        setPicker();
    };
    document.addEventListener("pointerdown", outside, true);
    onCleanup(() => document.removeEventListener("pointerdown", outside, true));
  });
  function choose(name: Choice) {
    const side = picker();
    // Another one can be on its way.
    const same = name === selected() && !(side === "compare" && props.busy);
    setPicker();
    if (same) return props.focus();
    if (typeof name === "number") return props.revision(name);
    props.choose(side === "at" ? { at: name ?? undefined } : { compare: name });
  }
  return (
    <Show when={props.git} fallback={<span>Working tree</span>}>
      <button
        class="selector btn"
        type="button"
        aria-label="At"
        aria-expanded={picker() === "at"}
        aria-description={tip("head")}
        onMouseEnter={show}
        onMouseLeave={leave}
        onFocus={show}
        onBlur={hide}
        onClick={(e) => open("at", e.currentTarget)}
      >
        <span class="cut">{head()}</span>{" "}
        <Show when={props.payload.head.branch}>
          {(branch) => <span class="branch cut">{branch()}</span>}
        </Show>
        <Icon name="down" />
      </button>
      <span class="against">
        vs
        <button
          class="selector btn"
          ref={button}
          type="button"
          aria-label="Compare with"
          aria-expanded={picker() === "compare"}
          aria-description={tip("base")}
          onMouseEnter={show}
          onMouseLeave={leave}
          onFocus={show}
          onBlur={hide}
          aria-busy={props.busy}
          classList={{ none: !props.shown }}
          onClick={(e) => open("compare", e.currentTarget)}
        >
          <span class="cut">{label(props.shown)}</span> <Icon name="down" />
        </button>
      </span>
      <Show when={picker()} keyed>
        <div
          class="picker"
          ref={(el) => {
            fades(el);
            opens(
              el,
              () => {
                setPicker();
                props.focus();
              },
              { scrolls: ".choices" },
            );
          }}
          role="dialog"
          aria-label={
            picker() === "compare"
              ? "Choose what to compare"
              : "Choose what to read"
          }
          // In CSS, so that it stays in a window that gets smaller.
          style={{
            left: `max(6px, min(${left()}px, 100vw - 272px))`,
            "--picker-top": `min(${top()}px, max(6px, 100vh - 160px))`,
          }}
        >
          <div class="cap bar">
            <span>{picker() === "compare" ? "Compare with" : "At"}</span>
          </div>
          <input
            aria-label="Search branches, tags or commits"
            placeholder="Commit, HEAD~5"
            ref={(el) => queueMicrotask(() => el.focus())}
            value={text()}
            onInput={(e) => {
              list.scrollTop = 0;
              setText(e.currentTarget.value);
              setCursor();
            }}
            onKeyDown={(e) => {
              const id = choice(e, "open", "choose_previous", "choose_next");
              if (id === "open") {
                const name = choices()[index()];
                if (name !== undefined) choose(name);
              } else if (id) {
                const next = index() + (id === "choose_previous" ? -1 : 1);
                // Scrolling can hide the current row. At either end an arrow
                // selects that row for Enter without changing the index.
                if (next < 0 || next >= choices().length) revealChoice();
                setCursor(
                  choices()[Math.max(0, Math.min(choices().length - 1, next))],
                );
              } else return;
              e.preventDefault();
              e.stopPropagation();
            }}
          />
          <Show when={error()}>
            <div class="hint">{error()}</div>
          </Show>
          <div class="choices" ref={list}>
            <For each={choices()}>
              {(name, i) => (
                <button
                  type="button"
                  classList={{ none: name === null, chosen: index() === i() }}
                  title={typeof name === "string" ? name : label(name)}
                  onClick={() => choose(name)}
                >
                  <Show
                    when={name !== text().trim() || name === selected()}
                    fallback={name}
                  >
                    <span>{name === selected() ? "●" : "○"}</span>
                    {rowLabel(name)}
                  </Show>
                </button>
              )}
            </For>
          </div>
        </div>
      </Show>
    </Show>
  );
}
