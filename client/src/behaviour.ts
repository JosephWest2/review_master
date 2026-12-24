import { type Accessor, batch, createSignal } from "solid-js";
import { request } from "./api";
import shortcuts from "./shortcuts.json";

// What each setting is until the daemon answers. The registry declares them.
const initial = {
  "viewer.side_panel": true,
  "viewer.reading_list": true,
  "viewer.hide_read": false,
  "viewer.expand_notes": true,
  "viewer.open_summary": false,
  "viewer.hover_cards": true,
  "viewer.peek_lines": 18,
  "viewer.earlier_lists": 8,
  "viewer.refresh_ms": 2500,
  "review.after_check": "next_with_x" as "next_with_x" | "always_next" | "stay",
  "review.after_answer": "launcher" as "launcher" | "next_review" | "stay",
  "explorer.open": true,
  "explorer.changed_only": false,
  "explorer.join_folders": true,
  "search.match_case": false,
  "search.whole_word": false,
  "search.regex": false,
  "search.changed_only": false,
  "launcher.sort": "newest" as "newest" | "oldest" | "title",
  "launcher.mode": "any" as "any" | "blocking" | "non_blocking",
  "launcher.flagged_only": false,
  "launcher.show_resolved": false,
  "notify.brief_ms": 3000,
};
type Sections = typeof shortcuts;
export type Shortcut = {
  [S in keyof Sections]: keyof Sections[S];
}[keyof Sections];
type Values = typeof initial & Record<`shortcuts.${Shortcut}`, string[]>;
type Key = keyof Values;

const keys = Object.values(shortcuts).flatMap((rows) =>
  Object.entries(rows).map(([id, row]): [string, unknown] => [
    `shortcuts.${id}`,
    row[2],
  ]),
);
export const shortcutOf = (key: string) =>
  key.startsWith("shortcuts.") ? (key.slice(10) as Shortcut) : undefined;
const signals = new Map(
  [...Object.entries(initial), ...keys].map(([key, value]) => [
    key,
    createSignal<unknown>(value),
  ]),
);
export const behaves = (key: string) => signals.has(key);
export const behaviour = <K extends Key>(key: K) =>
  signals.get(key)?.[0]() as Values[K];

// Starts from its setting and follows it until the reader makes a choice here.
export function starting<K extends Key>(key: K) {
  type Value = Values[K] extends boolean ? boolean : Values[K];
  const [own, choose] = createSignal<Value>();
  const value: Accessor<Value> = () => own() ?? (behaviour(key) as Value);
  return [value, (next?: Value) => void choose(() => next)] as const;
}

export interface SettingValue {
  key: string;
  value: unknown;
  overrides?: number;
}
export async function readSettings(keys: string[], repo?: string) {
  const { settings } = await request<{ settings: SettingValue[] }>(
    "find_settings",
    { keys, repo },
  );
  return settings;
}

// Whether the newest read has been answered. After a failed one, the values
// already here are the ones to go by.
const [answered, setAnswered] = createSignal(false);

export { answered };

let latest: Promise<void>;
let version = 0;
export function loadBehaviour() {
  latest = load(++version);
  return latest;
}
// A read that a newer one overtook waits for it.
async function load(id: number): Promise<void> {
  try {
    const settings = await readSettings([...signals.keys()]);
    if (id !== version) return latest;
    batch(() => {
      for (const { key, value } of settings) signals.get(key)?.[1](() => value);
      setAnswered(true);
    });
  } catch (error) {
    if (id !== version) return latest;
    setAnswered(true);
    throw error;
  }
}
