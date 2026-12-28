import { createSignal, For, Index, onCleanup, onMount, Show } from "solid-js";
import type { Shortcut } from "./behaviour";
import {
  browserKeeps,
  clashes,
  label,
  pressed,
  record,
  shown,
  silent,
  typed,
} from "./commands";
import { type Base, line, type Setting } from "./Settings";

// The keys of one command. A click on the row or a key records another in its
// place, and what is pressed is saved at once.
export function ShortcutField(props: {
  id: Shortcut;
  setting: Setting;
  description?: string;
  value: string[];
  base: Base;
  // What was saved before the last change here.
  before?: string[];
  setBefore: (keys: string[]) => void;
  save: (value: string[], base: Base) => void;
  // The keys of any command, with a change that is still being saved.
  keys: (id: Shortcut) => string[];
  // Saves the keys of another command. Its row shows the text if that fails.
  give: (id: Shortcut, keys: string[], failed: string) => void;
  // Giving another command keys would drop a change that is being saved, or
  // that failed.
  saving: (id: Shortcut) => boolean;
  unsaved: (id: Shortcut) => boolean;
}) {
  const name = props.setting.label;
  let box!: HTMLDivElement;
  // The key being replaced, or the end to add one, and what it began with. A
  // change from elsewhere in the meantime is then a conflict to settle.
  const [edit, setEdit] = createSignal<{
    at: number;
    typing?: boolean;
    value: string[];
    base: Base;
  }>();
  const recording = () => edit()?.at;
  const value = () => edit()?.value ?? props.value;
  const [held, setHeld] = createSignal("");
  const saved = () => props.setting.value as string[];
  const isNew = (key: string) => !!props.before && !props.before.includes(key);
  const others = (key: string) => clashes(props.id, key, props.keys);
  // A key that this command gave up and nothing else has taken.
  const spare = () =>
    props.before?.find((key) => !saved().includes(key) && !others(key).length);
  let listening: AbortController | undefined;

  function stop() {
    listening?.abort();
    listening = undefined;
    record();
    setEdit();
  }
  onCleanup(stop);
  function begin(at: number, typing?: boolean) {
    const next = {
      at,
      typing,
      // The settings store changes its arrays in place.
      value: [...value()],
      base: edit()?.base ?? props.base,
    };
    stop();
    setEdit(next);
  }
  function start(at: number) {
    begin(at);
    setHeld("");
    record((e) => {
      const key = pressed(e);
      const defaults = props.setting.default as string[];
      setHeld(pressed(e, ""));
      if (silent.test(e.key) || e.repeat || e.isComposing) return;
      const cancel = key === "Escape" && !defaults.includes(key);
      if (cancel || e.key === "Tab") stop();
      else set(at, [key]);
    });
    listening = new AbortController();
    const { signal } = listening;
    window.addEventListener("keyup", (e) => setHeld(pressed(e, "")), {
      signal,
      capture: true,
    });
    document.addEventListener(
      "pointerdown",
      (e) => {
        if (!box.contains(e.target as Node)) stop();
      },
      { signal, capture: true },
    );
  }
  function type() {
    begin(recording() ?? 0, true);
    box.querySelector("textarea")?.focus();
  }
  const focus = (at: number) =>
    box.querySelectorAll<HTMLElement>(".shortcutKey > .btn")[at]?.focus();
  // Writes keys in the place of one, which is none at the end of the list.
  function set(at: number, next: string[]) {
    const old = value();
    const base = edit()?.base ?? props.base;
    stop();
    if (next.join() !== (old[at] ?? "")) {
      props.save([...old.slice(0, at), ...next, ...old.slice(at + 1)], base);
    }
    focus(next.length ? at : value().length);
  }
  function settle(other: Shortcut, key: string) {
    const swap = spare();
    props.give(
      other,
      props.keys(other).flatMap((k) => (k !== key ? k : swap ? [swap] : [])),
      `${shown(key)} is still shared with ${name}.`,
    );
    focus(0);
  }
  onMount(() =>
    box.closest("fieldset")?.addEventListener("click", (e) => {
      const hit = (e.target as Element).closest("button,textarea,.warning");
      if (!hit && recording() === undefined) {
        start(0);
        focus(0);
      }
    }),
  );

  const Key = (at: number) => (
    <button
      type="button"
      class="btn"
      aria-pressed={recording() === at}
      aria-label={
        recording() === at
          ? undefined
          : at < value().length
            ? `Change ${shown(value()[at])} for ${name}`
            : `Add a key for ${name}`
      }
      aria-describedby={props.description}
      onClick={() => start(at)}
    >
      <Show
        when={recording() === at}
        fallback={
          at < value().length ? shown(value()[at]) : at ? "+" : "Add a key"
        }
      >
        {held() ? `${shown(held())}…` : "Press the keys"}
      </Show>
    </button>
  );
  return (
    <div class="shortcut" ref={box}>
      <Index each={[...value(), ""]}>
        {(key, at) => (
          <Show
            when={edit()?.typing && recording() === at}
            fallback={
              <span class="shortcutKey">
                {Key(at)}
                <Show when={key() && recording() !== at}>
                  <button
                    type="button"
                    aria-label={`Remove ${shown(key())} from ${name}`}
                    onClick={() => set(at, [])}
                  >
                    ×
                  </button>
                </Show>
                <Show when={recording() === at}>
                  <button type="button" class="link" onClick={type}>
                    Type it
                  </button>
                </Show>
              </span>
            }
          >
            <textarea
              {...line}
              aria-label={`Keys for ${name}`}
              placeholder="Such as Ctrl-k or F8"
              value={key()}
              onChange={(e) =>
                set(at, e.currentTarget.value.split(/\s+/).filter(Boolean))
              }
              onBlur={stop}
            />
          </Show>
        )}
      </Index>
      <For each={saved()}>
        {(key) => (
          <>
            <For each={others(key)}>
              {(other) => (
                <Show
                  when={isNew(key)}
                  fallback={
                    <small>
                      {shown(key)} is also {label(other)}.
                    </small>
                  }
                >
                  <div class="warning" role="alert">
                    {shown(key)} is also {label(other)}.
                    <Show
                      when={!props.unsaved(other)}
                      fallback=" It has a change that was not saved."
                    >
                      <Show when={spare()}>
                        {(old) => ` Swapping gives it ${shown(old())}.`}
                      </Show>
                    </Show>
                    <div class="flex">
                      <Show when={!props.unsaved(other)}>
                        <button
                          type="button"
                          class="btn"
                          disabled={props.saving(other)}
                          onClick={() => settle(other, key)}
                        >
                          {spare() ? "Swap" : "Remove it there"}
                        </button>
                      </Show>
                      <button
                        type="button"
                        class="btn"
                        onClick={() =>
                          props.setBefore([...(props.before ?? []), key])
                        }
                      >
                        Keep both
                      </button>
                    </div>
                  </div>
                </Show>
              )}
            </For>
            <Show
              when={
                typed(props.id, key) &&
                !(props.setting.default as string[]).includes(key)
              }
            >
              <small>In a text field, {shown(key)} goes to the text.</small>
            </Show>
            <Show when={browserKeeps(key)}>
              <small>
                The browser keeps {shown(key)} for itself. It works in the
                desktop window.
              </small>
            </Show>
          </>
        )}
      </For>
    </div>
  );
}
