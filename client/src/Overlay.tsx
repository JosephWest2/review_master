import { For, type JSX, onCleanup, onMount } from "solid-js";
import { closeKeys, closes } from "./commands";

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
}) {
  let dialog!: HTMLDialogElement;
  // Focus can fall to the page when a control in the dialog goes away.
  function key(e: KeyboardEvent) {
    if (e.defaultPrevented || !closes(e)) return;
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
    dialog.close();
  });
  return (
    <dialog
      class={props.class}
      aria-label={props.title}
      ref={dialog}
      onCancel={(e) => {
        e.preventDefault();
        props.close();
      }}
    >
      <div class="cap">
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
