import { For, type JSX, onCleanup, onMount } from "solid-js";
import { closeKeys, closes } from "./commands";
import { fadeOut } from "./motion";

export const CloseKeys = () => (
  <For each={closeKeys}>
    {(key) => (
      <>
        <kbd>{key === "Escape" ? "Esc" : key}</kbd>{" "}
      </>
    )}
  </For>
);

export function Overlay(props: {
  title: string;
  close: () => void;
  children: JSX.Element;
  class?: string;
  // The name a person's stylesheet has for it.
  area?: string;
}) {
  let dialog!: HTMLDialogElement;
  // The browser turns Escape into a cancel event, after a search field had
  // the chance to clear itself. The letter has to be handled here, also when
  // focus fell to the page because a control in the dialog went away.
  function key(e: KeyboardEvent) {
    if (e.defaultPrevented || e.key === "Escape" || !closes(e)) return;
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
          <CloseKeys />
          Close
        </button>
      </div>
      <div class="contents">{props.children}</div>
    </dialog>
  );
}
