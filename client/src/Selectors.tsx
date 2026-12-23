import {
  createEffect,
  createMemo,
  createSignal,
  For,
  on,
  onCleanup,
  Show,
} from "solid-js";
import { type Comparison, type Revision, request } from "./api";
import { closes } from "./commands";
import { Icon } from "./Icon";

type Choice = string | number | null;
const objectId = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/i;
function label(name?: Choice, shorten = true) {
  if (typeof name === "number") return `Revision ${name}`;
  if (name === "WORKTREE") return "Working tree";
  if (!name) return "None";
  return shorten && objectId.test(name)
    ? name.slice(0, 8)
    : name.replace(/^refs\/(heads|tags)\//, "");
}

export function Selectors(props: {
  snapshot: Comparison;
  payload: Revision["payload"];
  git: boolean;
  base?: string;
  bind: (open: () => void) => void;
  choose: (selection: { at?: string; compare?: string | null }) => void;
  focus: () => void;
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
  const choices = createMemo<Choice[]>(() => {
    const query = text().trim().toLowerCase();
    const active = selected();
    const compare = picker() === "compare";
    const matches = (name: Choice) =>
      label(name, false).toLowerCase().includes(query);
    const options: Choice[] = [];
    if (compare && matches(null)) options.push(null);
    // Keep a matching selection visible even beyond the branch result limit.
    if (active != null && matches(active)) options.push(active);
    if (active !== "WORKTREE" && matches("WORKTREE")) options.push("WORKTREE");
    for (const name of refs()) {
      if (options.length >= 200) break;
      if (name === active || (!query && name.startsWith("refs/tags/")))
        continue;
      if (matches(name)) options.push(name);
    }
    if (compare && !query) {
      for (let n = (props.snapshot.revision ?? 0) - 1; n > 0; n--)
        if (n !== active) options.push(n);
    }
    return options;
  });
  const index = createMemo(() => {
    // Refs can arrive between keystrokes and move earlier revisions down.
    const current = cursor() === undefined ? selected() : cursor();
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
    setLeft(Math.max(6, Math.min(innerWidth - 272, box.left)));
    setTop(Math.min(box.bottom + 4, Math.max(6, innerHeight - 160)));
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
          if (!stop.signal.aborted) setRefs(names);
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
        !event.target.closest(".picker,.selector")
      )
        setPicker();
    };
    document.addEventListener("pointerdown", outside, true);
    onCleanup(() => document.removeEventListener("pointerdown", outside, true));
  });
  function choose(name: Choice) {
    const side = picker();
    const same = name === selected();
    setPicker();
    if (same) return props.focus();
    if (typeof name === "number") return props.revision(name);
    props.choose(side === "at" ? { at: name ?? undefined } : { compare: name });
  }
  function confirm() {
    const name = choices()[index()];
    const typed = text().trim();
    if (typed && cursor() === undefined) {
      // Filtering ignores case. Git can resolve two different names that way.
      // Only the picker's own labels allow a case-insensitive confirmation.
      if (name === undefined) return choose(typed);
      if (typeof name === "string" && name !== "WORKTREE") {
        if (
          name !== selected() ||
          label(name) !== typed ||
          objectId.test(typed)
        )
          return choose(typed);
      } else if (label(name).toLowerCase() !== typed.toLowerCase()) {
        return choose(typed);
      }
    }
    if (name !== undefined) choose(name);
  }
  return (
    <Show when={props.git} fallback={<span>Working tree</span>}>
      <button
        class="selector btn"
        type="button"
        aria-label="At"
        aria-expanded={picker() === "at"}
        title={props.payload.head.commit ?? head()}
        onClick={(e) => open("at", e.currentTarget)}
      >
        <span class="cut">{head()}</span> <Icon name="down" />
      </button>
      vs
      <button
        class="selector btn"
        ref={button}
        type="button"
        aria-label="Compare with"
        aria-expanded={picker() === "compare"}
        title={props.base}
        classList={{ none: !props.base }}
        onClick={(e) => open("compare", e.currentTarget)}
      >
        <span class="cut">{label(props.base)}</span> <Icon name="down" />
      </button>
      <Show when={picker()} keyed>
        <div
          class="picker"
          style={{ left: `${left()}px`, "--picker-top": `${top()}px` }}
        >
          <div class="cap">
            <span>{picker() === "compare" ? "Compare with" : "At"}</span>
          </div>
          <input
            aria-label="Search branches, tags or commits"
            placeholder="Search…"
            ref={(el) => queueMicrotask(() => el.focus())}
            value={text()}
            onInput={(e) => {
              list.scrollTop = 0;
              setText(e.currentTarget.value);
              setCursor();
            }}
            onKeyDown={(e) => {
              if (e.isComposing) return;
              if (closes(e)) {
                setPicker();
                props.focus();
              } else if (e.key === "Enter") {
                confirm();
              } else if (["ArrowUp", "ArrowDown"].includes(e.key)) {
                const next = index() + (e.key === "ArrowUp" ? -1 : 1);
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
          <div class="choices" ref={list}>
            <For each={choices()}>
              {(name, i) => (
                <button
                  type="button"
                  classList={{ none: name === null, chosen: index() === i() }}
                  title={typeof name === "string" ? name : label(name)}
                  onClick={() => choose(name)}
                >
                  <span>{name === selected() ? "●" : "○"}</span>
                  {label(name)}
                </button>
              )}
            </For>
            <Show when={text().trim() && !choices().length}>
              <button type="button" onClick={() => choose(text().trim())}>
                {text()}
              </button>
            </Show>
            <Show when={error()}>
              <div class="hint">{error()}</div>
            </Show>
          </div>
        </div>
      </Show>
    </Show>
  );
}
