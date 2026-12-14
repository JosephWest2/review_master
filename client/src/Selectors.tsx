import {
  createEffect,
  createMemo,
  createSignal,
  For,
  onCleanup,
  Show,
} from "solid-js";
import { type Comparison, type Revision, request } from "./api";
import { Icon } from "./Icon";

type Choice = string | number | null;
function label(name?: Choice) {
  if (typeof name === "number") return `Revision ${name}`;
  if (name === "WORKTREE") return "Working tree";
  if (!name) return "None";
  return /^[0-9a-f]{40,}$/.test(name)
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
  const [cursor, setCursor] = createSignal<number>();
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
    if (picker() === "compare" && props.snapshot.base_revision)
      return props.snapshot.base_revision;
    const requested =
      picker() === "at" ? props.payload.head.requested : props.base;
    if (!requested) return null;
    if (requested === "WORKTREE") {
      return picker() === "at" && !props.payload.head.live
        ? undefined
        : requested;
    }
    if (refs().includes(requested)) return requested;
    // A short ref names the tag when a local branch has the same name.
    for (const prefix of ["refs/", "refs/tags/", "refs/heads/"]) {
      if (refs().includes(prefix + requested)) return prefix + requested;
    }
  });
  const choices = createMemo<Choice[]>(() => {
    const query = text().trim().toLowerCase();
    const active = selected();
    const compare = picker() === "compare";
    const matches = (name: Choice) => label(name).toLowerCase().includes(query);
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
    const current = selected();
    return (
      cursor() ??
      (current === undefined ? 0 : Math.max(0, choices().indexOf(current)))
    );
  });
  createEffect(() => {
    if (!picker()) return;
    list.children[index()]?.scrollIntoView({ block: "nearest" });
  });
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
    request<string[]>("refs", props.snapshot)
      .then(setRefs)
      .catch((e) => setError(e.message));
  }
  props.bind(() => open("compare", button));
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
    setPicker();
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
              setText(e.currentTarget.value);
              setCursor();
              list.scrollTop = 0;
            }}
            onKeyDown={(e) => {
              if (e.isComposing) return;
              if (e.key === "Escape") {
                setPicker();
                props.focus();
              } else if (e.key === "Enter") {
                const name = choices()[index()];
                if (
                  text().trim() &&
                  (name === undefined ||
                    (cursor() === undefined &&
                      label(name).toLowerCase() !==
                        text().trim().toLowerCase()))
                )
                  choose(text().trim());
                else if (name !== undefined) choose(name);
              } else if (["ArrowUp", "ArrowDown"].includes(e.key)) {
                setCursor(
                  Math.max(
                    0,
                    Math.min(
                      choices().length - 1,
                      index() + (e.key === "ArrowUp" ? -1 : 1),
                    ),
                  ),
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
