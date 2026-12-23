import { createSignal, For, Index, onCleanup, onMount, Show } from "solid-js";
import type { Shortcut } from "./behaviour";
import {
  browserKeeps,
  clashes,
  keys,
  label,
  pressed,
  record,
  shown,
} from "./commands";
import { line, type Setting } from "./Settings";

// Keys that type nothing by themselves.
const silent =
  /^(Alt|AltGraph|CapsLock|Control|Dead|Fn|FnLock|Meta|NumLock|Process|Shift|Unidentified)$/;

// The keys of one command. A click on the row or a key records another in its
// place, and what is pressed is saved at once.
export function ShortcutField(props: {
  id: Shortcut;
  setting: Setting;
  description: string;
  value: string[];
  save: (value: string[]) => void;
  // Gives another command its keys.
  give: (key: string, value: string[]) => void;
}) {
  const name = props.setting.label;
  let box!: HTMLDivElement;
  // The place of the key being replaced, or the end to add one.
  const [recording, setRecording] = createSignal<number>();
  const [typing, setTyping] = createSignal(false);
  const [held, setHeld] = createSignal("");
  // The last change here, until its clash is settled.
  const [changed, setChanged] = createSignal<{ at: number; was?: string }>();
  let listening: AbortController | undefined;

  function stop() {
    listening?.abort();
    listening = undefined;
    record();
    setRecording();
    setTyping(false);
  }
  onCleanup(stop);
  function start(at: number) {
    stop();
    setHeld("");
    setRecording(at);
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
    window.addEventListener("blur", (e) => e.target === window && stop(), {
      signal,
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
    const at = recording();
    stop();
    setRecording(at);
    setTyping(true);
    box.querySelector("textarea")?.focus();
  }
  // Keys written in the place of one, which is none at the end of the list.
  function put(at: number, ...next: string[]) {
    props.save([
      ...props.value.slice(0, at),
      ...next,
      ...props.value.slice(at + 1),
    ]);
  }
  const focus = (at: number) =>
    box.querySelectorAll<HTMLElement>(".shortcutKey > .btn")[at]?.focus();
  function set(at: number, next: string[]) {
    stop();
    const was = props.value[at];
    if (next.join() !== (was ?? "")) {
      setChanged({ at, was });
      put(at, ...next);
    }
    focus(at);
  }
  function remove(at: number) {
    setChanged();
    put(at);
    focus(props.value.length);
  }
  function settle(other: Shortcut, key: string) {
    const was = changed()?.was;
    props.give(
      `shortcuts.${other}`,
      keys(other).flatMap((k) => (k !== key ? k : was ? [was] : [])),
    );
    setChanged();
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
          : at < props.value.length
            ? `Change ${shown(props.value[at])} for ${name}`
            : `Add a key for ${name}`
      }
      aria-describedby={props.description}
      onClick={() => start(at)}
    >
      <Show
        when={recording() === at}
        fallback={
          at < props.value.length
            ? shown(props.value[at])
            : at
              ? "+"
              : "Add a key"
        }
      >
        {held() ? `${shown(held())}…` : "Press the keys"}
      </Show>
    </button>
  );
  return (
    <div class="shortcut" ref={box}>
      <Index each={[...props.value, ""]}>
        {(key, at) => (
          <Show
            when={typing() && recording() === at}
            fallback={
              <span class="shortcutKey">
                {Key(at)}
                <Show when={key() && recording() !== at}>
                  <button
                    type="button"
                    aria-label={`Remove ${shown(key())} from ${name}`}
                    onClick={() => remove(at)}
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
      <For each={props.value}>
        {(key, at) => (
          <>
            <For each={clashes(props.id, key)}>
              {(other) => (
                <Show
                  when={changed()?.at === at()}
                  fallback={
                    <small>
                      {shown(key)} is also {label(other)}.
                    </small>
                  }
                >
                  <div class="warning" role="alert">
                    {shown(key)} is also {label(other)}.
                    <Show when={changed()?.was}>
                      {(was) => ` Swapping gives it ${shown(was())}.`}
                    </Show>
                    <div class="flex">
                      <button
                        type="button"
                        class="btn"
                        onClick={() => settle(other, key)}
                      >
                        {changed()?.was ? "Swap" : "Remove it there"}
                      </button>
                      <button
                        type="button"
                        class="btn"
                        onClick={() => setChanged()}
                      >
                        Keep both
                      </button>
                    </div>
                  </div>
                </Show>
              )}
            </For>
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
