import type { JSX } from "solid-js";

const icons = {
  panel: "M3 4h18v16H3z M9 4v16",
  eye: "M2 12Q12 -2 22 12Q12 26 2 12z M15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0",
  hidden: "M3 3l18 18M9 6Q16 4 22 12l-3 4M15 18Q8 20 2 12l3-4",
  check: "m5 12 5 5 9-10",
  plus: "M12 5v14M5 12h14",
  close: "M6 6l12 12M6 18 18 6",
  settings:
    "M10 2h4l.5 2.3 1.5.7 2-1.3 2.3 2.3L19 8l.7 1.5L22 10v4l-2.3.5L19 16l1.3 2-2.3 2.3-2-1.3-1.5.7L14 22h-4l-.5-2.3L8 19l-2 1.3L3.7 18 5 16l-.7-1.5L2 14v-4l2.3-.5L5 8 3.7 6 6 3.7 8 5l1.5-.7z M15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0",
  flag: "M5 21V4h14l-3 5 3 5H5",
  filter: "M3 5h18l-7 8v7l-4-2v-5z",
  down: "m6 9 6 6 6-6",
  // Turns down when its section is open.
  arrow: "m9 6 6 6-6 6",
  left: "m15 6-6 6 6 6",
  right: "m9 6 6 6-6 6",
  summary: "M6 3h9l4 4v14H5V3h1m8 0v5h5M9 12h6m-6 4h5",
  feedback: "M4 4h16v12h-9l-5 4v-4H4z",
  copy: "M9 9h11v11H9zM5 15H4V4h11v1",
  editor: "M14 4H4v16h16V10M10 14 21 3m-7 0h7v7",
  unified: "M3 4h18v16H3zM7 9.5h10M7 14.5h10",
  split: "M3 4h18v16H3zM12 4v16",
  // The old side is only hinted at.
  new: "M11 4h10v16H11zM7 4H3v3M3 10.5v3M3 17v3h4",
  whole: "M4 5h16M4 9.7h16M4 14.3h16M4 19h10",
  // The lines between are folded.
  changes: "M4 12h16M8.5 3.5 12 7l3.5-3.5M8.5 20.5 12 17l3.5 3.5",
  wrap: "M3 6h18M3 12h14a3 3 0 1 1 0 6h-6m3-3-3 3 3 3M3 18h3",
};
export function Icon(props: {
  name: keyof typeof icons;
  // Where nothing else says what it means.
  label?: string;
  children?: JSX.Element;
}) {
  return (
    <svg
      width="16"
      height="16"
      viewBox="0 0 24 24"
      data-icon={props.name}
      fill="none"
      role={props.label ? "img" : undefined}
      aria-label={props.label}
      aria-hidden={props.label ? undefined : "true"}
      stroke="currentColor"
      stroke-width="1.7"
      stroke-linejoin="round"
      stroke-linecap="round"
    >
      <path d={icons[props.name]} />
      {props.children}
    </svg>
  );
}
