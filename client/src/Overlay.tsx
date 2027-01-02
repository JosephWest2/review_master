import {
  createEffect,
  createSignal,
  For,
  type JSX,
  onCleanup,
  onMount,
} from "solid-js";
import {
  choice,
  closes,
  edits,
  keepOpen,
  keys,
  type Shortcut,
  shown,
  spoken,
  writable,
} from "./commands";
import { fadeOut } from "./motion";

// Whether the focus is where text is typed.
const [typing, setTyping] = createSignal(false);
for (const event of ["focusin", "focusout"])
  document.addEventListener(event, (e) =>
    setTyping(event === "focusin" && writable(e.target as Element)),
  );

// The keys in use for a command, each followed by a space. A button has them as
// its shortcuts, and not in its name.
export function Keys(props: {
  id: Shortcut;
  first?: boolean;
  // Letters are text here, wherever the focus is.
  writes?: boolean;
}) {
  let marks!: HTMLSpanElement;
  onMount(() => {
    const button = marks.closest("button");
    if (!button) return;
    marks.ariaHidden = "true";
    createEffect(() =>
      button.setAttribute("aria-keyshortcuts", spoken(props.id)),
    );
  });
  return (
    <span class="keys" ref={marks}>
      <For
        each={keys(props.id)
          // Where text is typed, a letter does not close.
          .filter(
            (key) =>
              props.id !== "close" ||
              !(props.writes || typing()) ||
              !edits(key),
          )
          .slice(0, props.first ? 1 : undefined)}
      >
        {(key) => (
          <>
            <kbd>{shown(key)}</kbd>{" "}
          </>
        )}
      </For>
    </span>
  );
}

export type SymbolBox = "find_symbol" | "file_symbols";
export function Overlay(props: {
  title: string;
  close: () => void;
  children: JSX.Element;
  class?: string;
  // The name a person's stylesheet has for it.
  area?: string;
  // Letters are text in it, so that only the other keys close it.
  writes?: boolean;
  // Goes on with the box for names, where nothing written is lost by it.
  symbols?: (id: SymbolBox) => void;
}) {
  let dialog!: HTMLDialogElement;
  // The browser turns Escape into a cancel event for the dialog on top. Only a
  // search field would clear itself first, and closes the dialog here instead.
  // `keepOpen` stops the event when the key does not close. Any other key has to
  // be handled here, also when focus fell to the page because a control in the
  // dialog went away.
  function key(e: KeyboardEvent) {
    keepOpen(e);
    // The browser would open a window of its own for these.
    const names = choice(e, "find_symbol", "file_symbols");
    if (names && !e.defaultPrevented) {
      e.preventDefault();
      props.symbols?.(names);
      return;
    }
    const search =
      e.target instanceof HTMLInputElement &&
      e.target.type === "search" &&
      dialog.contains(e.target);
    if (e.defaultPrevented || !closes(e) || (e.key === "Escape" && !search))
      return;
    e.preventDefault();
    props.close();
  }
  onMount(() => {
    document.addEventListener("keydown", key);
    dialog.showModal();
    dialog.querySelector<HTMLElement>("[data-first]")?.focus();
  });
  onCleanup(() => {
    document.removeEventListener("keydown", key);
    fadeOut(dialog);
    dialog.close();
    // Closing gives the focus back. Chrome then drops what is typed in a text
    // field when the dialog had its own field focused and is removed at once,
    // until the field gets the focus again.
    const field = document.activeElement;
    if (field instanceof HTMLElement && field.matches("input,textarea")) {
      field.blur();
      field.focus({ preventScroll: true });
    }
  });
  return (
    <dialog
      class={props.class}
      data-area={props.area ?? "pop-up"}
      aria-label={props.title}
      ref={dialog}
      onCancel={(e) => {
        e.preventDefault();
        props.close();
      }}
    >
      <div class="cap bar">
        <span>{props.title}</span>
        <button type="button" onClick={props.close}>
          <Keys id="close" writes={props.writes} />
          Close
        </button>
      </div>
      <div class="contents">{props.children}</div>
    </dialog>
  );
}
