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

function label(name?: string) {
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
  const [index, setIndex] = createSignal(0);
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
  const selected = createMemo(() => {
    const requested =
      picker() === "at" ? props.payload.head.requested : props.base;
    if (!requested) return null;
    if (requested === "WORKTREE") {
      return picker() === "at" && !props.payload.head.live
        ? undefined
        : requested;
    }
    if (refs().includes(requested)) return requested;
    const branch = `refs/heads/${requested}`;
    return refs().includes(branch) ? branch : `refs/tags/${requested}`;
  });
  const choices = createMemo(() => {
    const query = text().trim().toLowerCase();
    const active = selected();
    const names = refs().filter(
      (name) => !name.startsWith("refs/tags/") || query || name === active,
    );
    const options = [
      ...(picker() === "compare" ? [null] : []),
      "WORKTREE",
      ...names,
    ];
    // Put the current choice under the initial keyboard highlight before limiting results.
    if (!query && active) {
      const current = options.indexOf(active);
      if (current > 0) options.unshift(...options.splice(current, 1));
    }
    return options
      .filter((name) =>
        label(name ?? undefined)
          .toLowerCase()
          .includes(query),
      )
      .slice(0, 200);
  });
  function open(side: "at" | "compare", target: HTMLElement) {
    if (picker() === side) {
      setPicker();
      return;
    }
    const box = target.getBoundingClientRect();
    setLeft(Math.max(6, Math.min(innerWidth - 272, box.left)));
    setTop(box.bottom + 4);
    setText("");
    setIndex(0);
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
  function choose(name: string | null) {
    const side = picker();
    setPicker();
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
        <div class="picker" style={{ left: `${left()}px`, top: `${top()}px` }}>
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
              setIndex(0);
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
                    (!index() &&
                      label(name ?? undefined).toLowerCase() !==
                        text().trim().toLowerCase()))
                )
                  choose(text().trim());
                else if (name !== undefined) choose(name);
              } else if (["ArrowUp", "ArrowDown"].includes(e.key)) {
                setIndex((i) =>
                  Math.max(
                    0,
                    Math.min(
                      choices().length - 1,
                      i + (e.key === "ArrowUp" ? -1 : 1),
                    ),
                  ),
                );
                list
                  .querySelector(".chosen")
                  ?.scrollIntoView({ block: "nearest" });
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
                  title={name ?? "None"}
                  onClick={() => choose(name)}
                >
                  <span>{name === selected() ? "●" : "○"}</span>
                  {label(name ?? undefined)}
                </button>
              )}
            </For>
            <Show when={picker() === "compare" && !text()}>
              <For
                each={Array.from(
                  { length: Math.max(0, (props.snapshot.revision ?? 0) - 2) },
                  (_, i) => (props.snapshot.revision ?? 0) - 2 - i,
                )}
              >
                {(n) => (
                  <button
                    type="button"
                    onClick={() => {
                      setPicker();
                      props.revision(n);
                    }}
                  >
                    Revision {n}
                  </button>
                )}
              </For>
            </Show>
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
