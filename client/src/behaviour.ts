import { type Accessor, batch, createSignal } from "solid-js";
import { request } from "./api";
import shortcuts from "./shortcuts.json";

// What each setting is until the daemon answers. The registry declares them.
const initial = {
  "viewer.side_panel": true,
  "viewer.reading_list": true,
  "viewer.hide_read": false,
  "viewer.expand_notes": true,
  "viewer.open_summary": "first" as "first" | "always" | "never",
  "viewer.revisions_in_bar": false,
  "viewer.hover_cards": true,
  "viewer.second_pane": "auto" as "auto" | "right" | "bottom",
  "viewer.close_first": "pointed" as "pointed" | "newest",
  "viewer.rest_ms": 150,
  "viewer.pin_limit": 3,
  "viewer.usage_rows": 8,
  "viewer.earlier_lists": 8,
  "viewer.refresh_ms": 2500,
  "viewer.context_lines": 3,
  "viewer.jump_position": "usual" as "usual" | "top" | "center",
  "viewer.after_last_change": "usual" as
    | "usual"
    | "first"
    | "stop"
    | "next_file",
  "viewer.autoscroll": 100,
  "viewer.changed_file": "ask" as "ask" | "reload",
  "viewer.list_paths": "name" as "name" | "folder" | "path",
  "review.after_check": "next_with_x" as "next_with_x" | "always_next" | "stay",
  "review.after_answer": "launcher" as "launcher" | "next_review" | "stay",
  "explorer.open": true,
  "explorer.changed_only": false,
  "explorer.hide_read": false,
  "explorer.join_folders": true,
  "explorer.order": "path" as "path" | "folders_first",
  "explorer.follow": true,
  "search.match_case": false,
  "search.whole_word": false,
  "search.regex": false,
  "search.changed_only": false,
  "launcher.sort": "newest" as "newest" | "oldest" | "title",
  "launcher.mode": "any" as "any" | "blocking" | "non_blocking",
  "launcher.flagged_only": false,
  "launcher.show_resolved": false,
  "notify.brief_ms": 3000,
  "notify.setting_ms": 15000,
  "notify.seconds": 0,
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
export async function readSettings(
  keys: string[],
  repo?: string,
  signal?: AbortSignal,
) {
  const { settings } = await request<{ settings: SettingValue[] }>(
    "find_settings",
    { keys, repo },
    signal,
  );
  return settings;
}

// Whether the newest read has been answered. After a failed one, the values
// already here are the ones to go by.
const [answered, setAnswered] = createSignal(false);
// Says which values are in use after a failed read, until one succeeds.
const [unread, setUnread] = createSignal("");

export { answered, unread };

// Milliseconds until the page goes on without an answer, which it still uses
// when it comes. An answer can wait for its turn behind the polls of other tabs.
const limit = 3000;
// A read that is lost altogether is given up after this. The next one gets
// longer, so that no answer is too slow every time.
let patience = 30_000;
let latest: Promise<void>;
let version = 0;
let reading: AbortController | undefined;
let failed = false;
let known = false;
// Settles once there are values to go by. It never rejects.
export function loadBehaviour() {
  failed = false;
  latest = load(++version);
  return latest;
}
// For when the daemon has answered something else. A read still under way is
// left alone, so there is never more than one.
export function retryBehaviour() {
  if (failed) void loadBehaviour();
}
function goOn(why: string) {
  batch(() => {
    setUnread(`${known ? "Earlier" : "Default"} settings are in use. ${why}`);
    setAnswered(true);
  });
}
// A newer read cancels this one, and whoever waits for it waits for the newer.
async function load(id: number): Promise<void> {
  reading?.abort();
  const control = new AbortController();
  reading = control;
  let late: number | undefined;
  const lost = window.setTimeout(() => {
    patience *= 2;
    control.abort(Error("No answer"));
  }, patience);
  const read = readSettings([...signals.keys()], undefined, control.signal)
    .then(
      (settings) => {
        if (id !== version) return;
        known = true;
        batch(() => {
          for (const { key, value } of settings)
            signals.get(key)?.[1](() => value);
          setUnread("");
          setAnswered(true);
        });
      },
      (error) => {
        if (id !== version) return;
        failed = true;
        const reason = error instanceof Error ? error.message : String(error);
        goOn(`Reading yours failed: ${reason}`);
      },
    )
    .finally(() => {
      clearTimeout(late);
      clearTimeout(lost);
    });
  const wait = new Promise<void>((done) => {
    late = window.setTimeout(() => {
      goOn("Yours have not arrived yet.");
      done();
    }, limit);
  });
  await Promise.race([read, wait]);
  if (id !== version) return latest;
}
