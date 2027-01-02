import { createSignal } from "solid-js";
import { answered, behaviour, type Shortcut } from "./behaviour";
import sections from "./shortcuts.json";

// The table names every command that has keys, by section. Each row holds its
// label, the places where it applies, its default keys and search words.
const table = Object.assign({}, ...Object.values(sections)) as Record<
  Shortcut,
  [label: string, places: string, keys: string[], words: string]
>;

// A page can be older than the daemon and not know one of its commands.
const about = (id: Shortcut) => table[id] ?? [id, "", [], ""];

export type { Shortcut };
export const mac = navigator.platform.startsWith("Mac");
export const desktop = navigator.userAgent.includes("Electron");
export const label = (id: Shortcut) => about(id)[0];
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
// Whether each word is in a name, or in that of a command and its search words.
export function finds(where: string | Command, text: string) {
  const all =
    typeof where === "string"
      ? where
      : [nameOf(where), where.id && about(where.id)[3]].join(" ");
  const words = text.toLowerCase().split(/\s+/);
  return words.every((word) => all.toLowerCase().includes(word));
}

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

// The keys as aria-keyshortcuts writes them.
export const spoken = (id: Shortcut) =>
  keys(id)
    .map((key) =>
      key
        .replace(/-?\+$/, (end) => end.replace("+", "Plus"))
        .replace("Ctrl-", mac ? "Meta-" : "Control-")
        .replace(/-(?=.)/g, "+"),
    )
    .join(" ");

// Text that ends in the key of a command, if it has one.
export function tip(text: string, id: Shortcut, before = " (", after = ")") {
  const [key] = keys(id);
  return key ? text + before + shown(key) + after : text;
}

// Keys that type nothing by themselves.
export const silent =
  /^(Alt|AltGraph|CapsLock|Control|Dead|Fn|FnLock|Meta|NumLock|Process|Shift|Unidentified)$/;

// Keys that write or move in a text field.
export const edits = (key: string) =>
  /^(Shift-)?.$/u.test(key) ||
  (mac && /^Alt-(Shift-)?.$/u.test(key)) ||
  /(^|-)(Space|Backspace|Delete|ArrowLeft|ArrowRight|Home|End)$/.test(key) ||
  /^Ctrl-(Shift-)?[acvxyz]$/.test(key);
// A press that writes one character, wherever there is a field for it.
export const types = (e: KeyboardEvent) =>
  [...e.key].length === 1 && !e.ctrlKey && !e.metaKey && edits(pressed(e));
// These do too, but have a use beside a one-line field, as in a list. Only
// zoom leaves them to the text.
const lines = /(^|-)(Enter|ArrowUp|ArrowDown|PageUp|PageDown)$/;
const writes = (id: Shortcut, key: string) =>
  edits(key) || (about(id)[1] === "desktop" && lines.test(key));
export const writable = (el: Element) =>
  el.matches("textarea,input:not([type=checkbox],[type=radio])");
const inText = ({ target }: Event) =>
  target instanceof HTMLElement &&
  (writable(target) || target.isContentEditable);

export function is(e: KeyboardEvent, id: Shortcut, key = pressed(e)) {
  return (
    !e.isComposing && keys(id).includes(key) && !(writes(id, key) && inText(e))
  );
}

// The first of some commands that a key is for.
export const choice = <T extends Shortcut>(e: KeyboardEvent, ...ids: T[]) =>
  ids.find((id) => is(e, id));

// Handlers of a closing key prevent the default, because closing can return
// focus to a field that would otherwise receive the letter.
export const closes = (e: KeyboardEvent) => is(e, "close");
// Escape leaves a text field, and a letter does not.
export const leaves = (e: KeyboardEvent) => closes(e) && !edits(pressed(e));
// A card that is open takes a closing key alone. What is under it takes the next.
export function closesCard(e: KeyboardEvent, card: unknown) {
  if (!card || !closes(e)) return;
  e.preventDefault();
  e.stopPropagation();
}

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
const [recorder, setRecorder] = createSignal<(e: KeyboardEvent) => void>();
export const record = (next?: (e: KeyboardEvent) => void) =>
  setRecorder(() => next);

// Holding a key closes one thing, checks off one entry, or is recorded once. Its
// repeats would otherwise close the next, check off what nobody has read, or be
// typed in the field that gets the focus back.
// An Escape that closes may repeat.
let held: string | undefined;
// Sees each key before the rest of the window does.
export function firstKey(e: KeyboardEvent) {
  const stop = () => {
    e.preventDefault();
    e.stopImmediatePropagation();
  };
  // A held key goes on repeating after another modifier.
  if (!e.repeat) {
    if (!silent.test(e.key))
      held =
        recorder() ||
        (e.key !== "Escape" && closes(e)) ||
        choice(e, "check_off", "tick_range", "definition", "second_pane")
          ? e.key.toLowerCase()
          : undefined;
  } else if (held === e.key.toLowerCase()) return stop();
  const recording = recorder();
  if (recording) {
    stop();
    recording(e);
    return;
  }
  if (!desktop) return;
  const zoom = zooms.find((id) => is(e, id));
  if (!zoom) return;
  stop();
  zoomBy(zoom);
}
// The desktop window listens for these. A browser tab has zoom of its own.
const zooms = ["zoom_in", "zoom_out", "zoom_reset"] as const;
export const zoomBy = (id: Shortcut) =>
  document.dispatchEvent(new Event(`rvw-${id}`));
// The window itself takes the zoom keys, because a page misses keys until it
// has loaded and painted. Keys that a text field may need stay with the page.
// The window uses the last command of a key, and the page the first. Until the
// settings arrive, the window goes on with the keys it has.
export function tellZoomKeys() {
  if (!answered()) return;
  const taken = recorder()
    ? []
    : zooms
        .flatMap((id) =>
          keys(id)
            .filter((key) => !writes(id, key))
            .map((key) => [key, id.slice(5)]),
        )
        .reverse();
  document.dispatchEvent(
    new CustomEvent("rvw-zoom_keys", { detail: JSON.stringify(taken) }),
  );
}

export function dispatch(commands: Command[], event: KeyboardEvent) {
  const { target } = event;
  const key = pressed(event);
  if (
    event.defaultPrevented ||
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
  const usable = commands.filter(
    (c) => c.id && c.enabled !== false && !inside(c.id) && is(event, c.id, key),
  );
  // A default gives way to a key that the person chose.
  const command =
    usable.find((c) => c.id && !about(c.id)[2].includes(key)) ?? usable[0];
  if (!command) return;
  event.preventDefault();
  command.run();
}

// The keys of a tree, list or divider, which act while it has the focus.
export function control(
  actions: Partial<Record<Shortcut, () => void>>,
  usable: () => boolean = () => true,
) {
  const ids = Object.keys(actions) as Shortcut[];
  return (e: KeyboardEvent) => {
    const id = usable() && choice(e, ...ids);
    if (!id) return;
    e.preventDefault();
    actions[id]?.();
  };
}

// These share a key on purpose. Each press does the first that applies.
const inTurn = [
  "close",
  "close_second_pane",
  "clear_selection",
  "focus_code",
  "cancel_drag",
];
const places = (id: Shortcut) => about(id)[1].split(" ");
// The search bar and the comment box handle keys that act only there.
const inside = (id: Shortcut) => /^(find|comment)$/.test(table[id][1]);
// The search bar and the comment box add their keys to those of the reader.
// Any other place takes a key before the reader sees it.
const together = (a: string, b: string) =>
  a === b ||
  [a, b].some((place) => place === "everywhere" || place === "desktop") ||
  /^(code (find|comment)|(find|comment) code)$/.test(`${a} ${b}`);
// Other commands that take the same key while this one applies, by the keys
// that `keys` gives for each.
export function clashes(
  id: Shortcut,
  key: string,
  keys: (id: Shortcut) => string[],
) {
  return (Object.keys(table) as Shortcut[]).filter(
    (other) =>
      other !== id &&
      keys(other).includes(key) &&
      !(inTurn.includes(id) && inTurn.includes(other)) &&
      places(id).some((a) => places(other).some((b) => together(a, b))),
  );
}

// Whether a command that acts where text is typed cannot have this key there.
export const typed = (id: Shortcut, key: string) =>
  writes(id, key) &&
  /everywhere|desktop|comment|find|launcher|choices/.test(about(id)[1]);

// A page never sees these, or cannot stop what the browser does with them: they
// open, close and change tabs and windows.
const kept = [
  /^Ctrl-([ntw]|Shift-w|F4|PageUp|PageDown)$/,
  navigator.userAgent.includes("Firefox")
    ? /^Ctrl-(q|Shift-(p|PageUp|PageDown))$/
    : /^(Ctrl-Shift-[nt]|Alt-F4)$/,
  ...(mac ? [/^(Ctrl-[q{}]|Alt-Ctrl-Arrow(Left|Right))$/] : []),
];
export const browserKeeps = (key: string) =>
  !desktop && kept.some((keys) => keys.test(key));
