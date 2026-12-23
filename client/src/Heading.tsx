import type { JSX } from "solid-js";
import { Icon } from "./Icon";

/** The bar over a side panel section. Clicking it opens or collapses the section. */
export function Heading(props: {
  title: string;
  expanded: boolean;
  toggle: () => void;
  children?: JSX.Element;
}) {
  return (
    <button
      type="button"
      class="heading"
      aria-expanded={props.expanded}
      onClick={props.toggle}
    >
      <Icon name={props.expanded ? "down" : "right"} />
      <span class="cut">{props.title}</span>
      {props.children}
    </button>
  );
}
