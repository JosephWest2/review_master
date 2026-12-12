import { type JSX, onCleanup, onMount } from "solid-js";

export function Overlay(props: {
  title: string;
  close: () => void;
  children: JSX.Element;
  class?: string;
}) {
  let dialog!: HTMLDialogElement;
  onMount(() => {
    dialog.showModal();
    dialog.querySelector<HTMLElement>("[data-first]")?.focus();
  });
  onCleanup(() => dialog.close());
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
          <kbd>Esc</kbd> Close
        </button>
      </div>
      <div class="contents">{props.children}</div>
    </dialog>
  );
}
