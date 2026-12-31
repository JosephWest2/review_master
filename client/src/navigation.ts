import type { Comparison, Item, Side, Target } from "./api";
import type { Drawing } from "./drawings";
import type { Opened } from "./viewer/rows";
import type { Source } from "./viewer/target";

export interface Position {
  went?: Source;
  side: Side;
  line: number;
  offset?: number;
  // How high the Find bar over the code was.
  findBar?: number;
  left?: Partial<Record<Side, number>>;
  passive?: boolean;
  baseId?: string;
  headId?: string;
  // The first line on screen that is in both files, with its old number.
  same?: { old: number; line: number; offset: number };
  // Without one, the text of the new line at the top, in the middle of the lines
  // around it.
  around?: (string | undefined)[];
  // The new and old line of each row that was whole on screen, and its offset.
  seen?: [number | undefined, number | undefined, number][];
  headAnchor?: number;
  headOffset?: number;
  // The line that was last clicked, for the Comment button. Whether the pointer has
  // gone to no other line since, and whether this layout did not show it.
  pressed?: { side: Side; line: number; marked?: boolean; hidden?: boolean };
  active?: {
    side: Side;
    line: number;
    column: number;
    lastColumn?: number;
    // Without one, a jump shows what is above it.
    offset?: number;
    headLine?: number;
    // Its old number, if the line is unchanged.
    old?: number;
    // The text of a line in the new file, in the middle of the lines around it.
    around?: (string | undefined)[];
    marker?: boolean;
  };
}
export interface Place extends Comparison {
  // The repository's reading list that was open.
  list?: string;
  item?: string;
  itemJump?: boolean;
  range?: { index: number; side: Side; first: number; last: number };
  // Where the reader was when an amendment changed the item, or another layout
  // was chosen. Opening the file again could otherwise take another of its
  // ranges for theirs.
  kept?: Place["range"];
  // The lines in the entry that an agent points at. The entry stays open.
  pointed?: Omit<NonNullable<Place["range"]>, "index">;
  target?: Target;
  position?: Position;
  // Opens at this change of the file.
  change?: "first" | "last";
  reading?: Pick<Item, "id" | "target">;
  changes?: boolean;
  split?: boolean;
  newOnly?: boolean;
  // Whether New only gave way to Split here. Only a place that was shown has
  // it. A new one shows its old lines.
  baseVisit?: boolean;
  badge?: string;
  // Whether a document was shown rendered or as source, and how far it was
  // scrolled past the start of the top-level block with this line.
  rendered?: boolean;
  // The match of Find that the reader was at, or one that they opened from a
  // search in all files, which has an end.
  match?: { side: string; line: number; column: number; end?: number };
  // The lines that were left out and opened.
  opened?: Opened;
  scrolled?: { line: number; into: number; drawings?: Drawing[] };
  // The heading that a link in a document named, for a place that was not shown yet.
  heading?: string;
}

export function itemPlace(snapshot: Comparison, item: Item): Place {
  const { target } = item;
  // Without lines of its own it is there for what changed in the file.
  const change =
    target.lines?.length || target.base_lines?.length ? undefined : "first";
  return { ...snapshot, item: item.id, target, change };
}

export function link(): Partial<Place> {
  const exploration_id = /^#explore=([a-f0-9]{64})\b/.exec(location.hash)?.[1];
  if (exploration_id) return { exploration_id };
  const match = /^\/r\/(rv_[a-f0-9]+)(?:\/([a-zA-Z0-9_-]+))?$/.exec(
    location.pathname,
  );
  return match ? { review_id: match[1], item: match[2] } : {};
}

// The window opens with the place that it was closed at in its address.
export function closedAt(): Place | undefined {
  const place = /[#&]place=(.+)$/.exec(location.hash)?.[1];
  try {
    if (place) return JSON.parse(decodeURIComponent(place));
  } catch {
    // The rest of the address still names a place.
  }
}

// A place from another version of the app can have another shape. Without what is
// not as it is here the file still opens, only not at its lines.
export function sound<T extends Partial<Place>>(place: T): T {
  const { target, ...rest } = place;
  const number = (value: unknown) => Number.isFinite(value);
  const line = (value: unknown) => Number.isInteger(value) && Number(value) > 0;
  const maybe = (value: unknown, is: (value: unknown) => boolean) =>
    value === undefined || is(value);
  const pairs = (value: unknown) =>
    Array.isArray(value) &&
    value.every(
      (pair) => Array.isArray(pair) && pair.length === 2 && pair.every(line),
    );
  // Each part, if there, has these fields.
  const has = (
    value: unknown,
    fields: Record<string, (value: unknown) => boolean>,
  ) =>
    typeof value === "object" &&
    value !== null &&
    Object.entries(fields).every(([name, is]) =>
      is((value as Record<string, unknown>)[name]),
    );
  const side = (value: unknown) => value === "head" || value === "base";
  const text = (value: unknown) => typeof value === "string";
  const at = { side, line };
  const parts: Record<string, (value: unknown) => boolean> = {
    position: (value) =>
      has(value, {
        ...at,
        offset: (v) => maybe(v, number),
        left: (v) => maybe(v, (v) => has(v, {})),
        same: (v) =>
          maybe(v, (v) => has(v, { old: line, line, offset: number })),
        around: (v) => maybe(v, Array.isArray),
        pressed: (v) => maybe(v, (v) => has(v, at)),
        active: (v) =>
          maybe(v, (v) =>
            has(v, {
              ...at,
              column: line,
              offset: (v) => maybe(v, number),
              around: (v) => maybe(v, Array.isArray),
            }),
          ),
        went: (v) =>
          maybe(v, (v) =>
            has(v, { ...at, path: text, columns: Array.isArray }),
          ),
      }),
    scrolled: (value) =>
      has(value, {
        line,
        into: number,
        drawings: (v) => maybe(v, Array.isArray),
      }),
    opened: (value) => has(value, { removed: pairs, unchanged: pairs }),
    match: (value) => has(value, { ...at, column: line }),
    range: (value) => has(value, { side, first: line, last: line }),
    kept: (value) => has(value, { side, first: line, last: line }),
    pointed: (value) => has(value, { side, first: line, last: line }),
  };
  const fits = Object.entries(parts).every(([name, is]) =>
    maybe(rest[name as keyof typeof rest], is),
  );
  if (!fits)
    for (const name of Object.keys(parts))
      delete rest[name as keyof typeof rest];
  if (!target || !has(target, { path: text })) return rest as T;
  const lines = [target.lines, target.base_lines].every((v) => maybe(v, pairs));
  return { ...rest, target: lines ? target : { path: target.path } } as T;
}

// The history entry of the place on screen. Another one is current on the
// launcher, while Back is loading and after it has failed.
let entry: string | undefined;
export const isCurrent = () => !!entry && history.state?.entry === entry;
// The browser's own name of that entry.
let key: string | undefined;
const current = () => window.navigation?.currentEntry?.key;
// Goes to the entry of the place on screen, so that those before and after it
// stay. Not every browser can.
export function comeBack() {
  if (!key || !window.navigation?.entries().some((e) => e.key === key))
    return false;
  const { committed, finished } = window.navigation.traverseTo(key);
  // Another navigation can overtake it.
  committed?.catch(() => {});
  finished?.catch(() => {});
  return true;
}

export function remember(place: Place, replace = false) {
  // Back and Forward deliberately return to the saved target.
  if (place.position?.passive)
    place = { ...place, position: { ...place.position, passive: false } };
  const url = !place.review_id
    ? `/#explore=${place.exploration_id}`
    : `/r/${place.review_id}${place.item ? `/${place.item}` : ""}`;
  entry = crypto.randomUUID();
  const state = { ...place, entry };
  if (replace) history.replaceState(state, "", url);
  else history.pushState(state, "", url);
  key = current();
}
// Save what became of the place on screen, in its own entry only.
export function update(place: Place) {
  if (isCurrent()) remember(place, true);
}
// Back or Forward now shows its place. A typed address has no entry of ours.
export function returned(place: Place) {
  entry = history.state?.entry;
  key = current();
  if (!entry) remember(place, true);
}
// How the entries that were left without a new one looked then: by Back, by
// Forward or with the page. The browser is at another entry by the time it tells
// of the first two, and an entry can only be changed while it is current.
const storage = "rvw.left";
function saved(): Record<string, Place> {
  try {
    return JSON.parse(sessionStorage.getItem(storage) ?? "{}");
  } catch {
    return {};
  }
}
export function leave(place: Place) {
  if (!entry) return;
  const { [entry]: _, ...others } = saved();
  const latest = Object.entries(others).slice(-49);
  try {
    sessionStorage.setItem(
      storage,
      JSON.stringify(Object.fromEntries([...latest, [entry, place]])),
    );
  } catch {
    // Storage can be full or refused. The entry has its own place.
  }
}
export const left = (): Place | undefined => saved()[history.state?.entry];
