import { Show } from "solid-js";
import { fileIcon, fileIconsShown } from "./fileIcons";

export function FileIcon(props: { name: string; folder?: boolean }) {
  return (
    <Show when={fileIconsShown()}>
      <svg class="treeIcon" aria-hidden="true">
        <use href={fileIcon(props.name, !!props.folder)} />
      </svg>
    </Show>
  );
}
