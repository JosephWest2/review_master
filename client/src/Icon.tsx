const icons = {
  panel: "M3 4h18v16H3z M9 4v16",
  eye: "M2 12Q12 -2 22 12Q12 26 2 12z M15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0",
  hidden: "M3 3l18 18M9 6Q16 4 22 12l-3 4M15 18Q8 20 2 12l3-4",
  plus: "M12 5v14M5 12h14",
  close: "M6 6l12 12M6 18 18 6",
  book: "M12 7Q7 4 2 6v13q5-2 10 1 5-3 10-1V6q-5-2-10 1v13",
  filter: "M3 5h18l-7 8v7l-4-2v-5z",
  down: "m6 9 6 6 6-6",
  right: "m9 6 6 6-6 6",
  summary: "M6 3h9l4 4v14H5V3h1m8 0v5h5M9 12h6m-6 4h5",
  wrap: "M3 6h18M3 12h14a3 3 0 1 1 0 6h-6m3-3-3 3 3 3M3 18h3",
};
export function Icon(props: { name: keyof typeof icons }) {
  return (
    <svg
      width="16"
      height="16"
      viewBox="0 0 24 24"
      fill="none"
      aria-hidden="true"
      stroke="currentColor"
      stroke-width="1.7"
      stroke-linejoin="round"
      stroke-linecap="round"
    >
      <path d={icons[props.name]} />
    </svg>
  );
}
