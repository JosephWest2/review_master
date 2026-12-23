import { onCleanup } from "solid-js";
import { behaviour, type Shortcut } from "./behaviour";
import sections from "./shortcuts.json";

// The table names every command that has keys, by section. Each row holds its
// label, the places where it applies, its default keys and search words.
const table = Object.assign({}, ...Object.values(sections)) as Record<
  Shortcut,
  [label: string, places: string, keys: string[], words: string]
>;

export type { Shortcut };
export const mac = navigator.platform.startsWith("Mac");
export const desktop = navigator.userAgent.includes("Electron");
export const label = (id: Shortcut) => table[id][0];
export const keys = (id: Shortcut) => behaviour(`shortcuts.${id}`);

export interface Command {
  // A command without one has no keys.
  id?: Shortcut;
  // Says more than the table's label.
  name?: string;
  run: () => void;
  enabled?: boolean;
}
export const nameOf = (c: Command) => c.name ?? (c.id ? label(c.id) : "");

// The one way the daemon writes a key. Ctrl is also Cmd. Shift counts for a
// letter or a named key. For any other character it only helps to type it.
export function pressed(e: KeyboardEvent, key = e.key) {
  // Option types other characters on macOS.
  if (mac && e.altKey && (key === "Dead" || /^[^ -~]$/u.test(key)))
    key = /^(?:Key|Digit)(.)$/.exec(e.code)?.[1] ?? key;
  const cased = !key || key.toLowerCase() !== key.toUpperCase();
  return [
    e.altKey && "Alt",
    (e.metaKey || e.ctrlKey) && "Ctrl",
    e.shiftKey && (cased || key === " ") && "Shift",
    key === " " ? "Space" : [...key].length === 1 ? key.toLowerCase() : key,
  ]
    .filter((part) => part !== false)
    .join("-");
}

const symbols: Record<string, string> = {
  Escape: "Esc",
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
};
export const shown = (key: string) =>
  key
    .replace(/\w+$/, (name) => symbols[name] ?? name)
    .replace("Ctrl-", mac ? "⌘-" : "Ctrl-");

export function tip(text: string, id: Shortcut) {
  const [key] = keys(id);
  return key ? `${text} (${shown(key)})` : text;
}

// Keys that write or move in a text field.
const edits = (key: string) =>
  /^(Shift-)?.$/u.test(key) ||
  (mac && /^Alt-(Shift-)?.$/u.test(key)) ||
  /(^|-)(Space|Backspace|Delete|ArrowLeft|ArrowRight|Home|End)$/.test(key) ||
  /^Ctrl-(Shift-)?[acvxyz]$/.test(key);
const inText = ({ target }: Event) =>
  target instanceof HTMLElement &&
  (target.matches("textarea,input:not([type=checkbox],[type=radio])") ||
    target.isContentEditable);

export function is(e: KeyboardEvent, id: Shortcut, key = pressed(e)) {
  return !e.isComposing && keys(id).includes(key) && !(edits(key) && inText(e));
}

// The command a list, tree or divider takes from a key. Holding Ctrl or Shift
// does not stop the arrows and Enter there, unless it makes another command.
export function choice<T extends Shortcut>(e: KeyboardEvent, ...ids: T[]) {
  const key = pressed(e);
  const plain = key.replace(/^(Ctrl-)?(Shift-)?(?=\w{2,}$)/, "");
  return ids.find((id) => is(e, id, key)) ?? ids.find((id) => is(e, id, plain));
}

// Handlers of a closing key prevent the default, because closing can return
// focus to a field that would otherwise receive the letter.
export const closes = (e: KeyboardEvent) => is(e, "close");
// Escape leaves a text field, and a letter does not.
export const leaves = (e: KeyboardEvent) => closes(e) && !edits(pressed(e));

// The browser closes a dialog on Escape unless its key press is prevented. It
// also clears a search field, which stays.
export function keepOpen(e: KeyboardEvent) {
  if (e.key !== "Escape" || closes(e) || e.isComposing) return;
  const { target } = e;
  if (
    !(
      target instanceof HTMLInputElement &&
      target.type === "search" &&
      target.value
    )
  )
    e.preventDefault();
}

// While a shortcut is being recorded, every key goes to the recorder.
let recorder: ((e: KeyboardEvent) => void) | undefined;
export const record = (next?: typeof recorder) => {
  recorder = next;
};

// Holding a key closes one thing. Its repeats would otherwise close the next,
// or be typed in the field that gets the focus back. Escape may repeat.
let held: string | undefined;
// Sees each key before the rest of the window does.
export function firstKey(e: KeyboardEvent) {
  const stop = () => {
    e.preventDefault();
    e.stopImmediatePropagation();
  };
  if (recorder) {
    stop();
    recorder(e);
    return;
  }
  if (!e.repeat)
    held = e.key !== "Escape" && closes(e) ? e.key.toLowerCase() : undefined;
  else if (held === e.key.toLowerCase()) return stop();
  if (!desktop) return;
  const zoom = (["zoom_in", "zoom_out", "zoom_reset"] as const).find((id) =>
    is(e, id),
  );
  if (!zoom) return;
  stop();
  zoomBy(zoom);
}
// The desktop window listens for these. A browser tab has zoom of its own.
export const zoomBy = (id: Shortcut) =>
  document.dispatchEvent(new Event(`rvw-${id}`));

export function dispatch(commands: Command[], event: KeyboardEvent) {
  const { target } = event;
  const key = pressed(event);
  if (
    event.defaultPrevented ||
    event.isComposing ||
    (target instanceof HTMLElement &&
      // A focused checkbox, radio button or list box does not use a closing letter.
      ((!(edits(key) && closes(event)) &&
        (target.matches("textarea,input,select") ||
          target.isContentEditable)) ||
        // Enter and Space press a focused button.
        (/^(Enter|Space)$/.test(key) &&
          target.matches("button,a[href],summary"))))
  )
    return;
  const command = commands.find(
    (c) => c.id && c.enabled !== false && is(event, c.id, key),
  );
  if (!command) return;
  event.preventDefault();
  command.run();
}

// Commands whose keys are handled where they apply, for the command palette.
const offers = new Set<() => Command[]>();
export const offered = () => [...offers].flatMap((list) => list());
export function offer(commands: () => Command[]) {
  offers.add(commands);
  onCleanup(() => offers.delete(commands));
}

// The keys of a tree, list or divider, which act while it has the focus.
export function control(
  actions: Partial<Record<Shortcut, () => void>>,
  usable: () => boolean = () => true,
  of?: string,
) {
  const list = Object.entries(actions) as [Shortcut, () => void][];
  offer(() =>
    list.map(([id, run]) => ({
      id,
      name: of && `${label(id)} · ${of}`,
      enabled: usable(),
      run,
    })),
  );
  return (e: KeyboardEvent) => {
    const id = usable() && choice(e, ...list.map(([id]) => id));
    if (!id) return;
    e.preventDefault();
    actions[id]?.();
  };
}

// These share a key on purpose. Each press does the first that applies.
const inTurn = ["close", "clear_selection", "focus_code", "cancel_drag"];
const places = (id: Shortcut) => table[id][1].split(" ");
const anywhere = (id: Shortcut) =>
  places(id).some((place) => place === "everywhere" || place === "desktop");
// Other commands that take the same key while this one applies.
export function clashes(id: Shortcut, key: string) {
  return (Object.keys(table) as Shortcut[]).filter(
    (other) =>
      other !== id &&
      keys(other).includes(key) &&
      !(inTurn.includes(id) && inTurn.includes(other)) &&
      (anywhere(id) ||
        anywhere(other) ||
        places(id).some((place) => places(other).includes(place))),
  );
}

const firefox = navigator.userAgent.includes("Firefox");
// A page never sees these, or cannot stop what the browser does with them.
export const browserKeeps = (key: string) =>
  !desktop &&
  (/^Ctrl-(Shift-)?[nqtw]$/.test(key) || (firefox && key === "Ctrl-Shift-p"));
