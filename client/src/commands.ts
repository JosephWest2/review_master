export interface Command {
  name: string;
  key?: string | readonly string[];
  run: () => void;
  enabled?: boolean;
}

const pressed = (e: KeyboardEvent) =>
  [
    e.altKey && "Alt",
    (e.metaKey || e.ctrlKey) && "Ctrl",
    e.shiftKey && e.key !== "?" && "Shift",
    e.key.length === 1 ? e.key.toLowerCase() : e.key,
  ]
    .filter(Boolean)
    .join("-");

export const closeKeys = ["Escape", "q"] as const;
const letter = closeKeys[1];

// Whether a key asks to close whatever is open. Only Escape does so from a
// text field. Handlers prevent the default, because closing can return focus
// to a field that would otherwise receive the letter.
export const closes = (e: KeyboardEvent) =>
  !e.isComposing &&
  (e.key === "Escape" ||
    (pressed(e) === letter &&
      !(
        e.target instanceof HTMLElement &&
        (e.target.matches("textarea,input:not([type=checkbox],[type=radio])") ||
          e.target.isContentEditable)
      )));

// Holding the letter closes one thing. Its repeats would otherwise close the
// next, or be typed in the field that gets the focus back.
let holding = false;
export function closeOnce(e: KeyboardEvent) {
  if (!e.repeat) holding = e.key !== "Escape" && closes(e);
  else if (holding && e.key.toLowerCase() === letter) {
    e.preventDefault();
    e.stopImmediatePropagation();
  }
}

export function dispatch(commands: Command[], event: KeyboardEvent) {
  if (
    event.defaultPrevented ||
    event.isComposing ||
    // A focused checkbox, radio button or list box does not use the closing letter.
    (!(event.key !== "Escape" && closes(event)) &&
      event.target instanceof HTMLElement &&
      (event.target.matches("textarea,input,select") ||
        event.target.isContentEditable))
  )
    return;
  const key = pressed(event);
  const command = commands.find(
    (c) => [c.key].flat().includes(key) && c.enabled !== false,
  );
  if (!command) return;
  event.preventDefault();
  command.run();
}
