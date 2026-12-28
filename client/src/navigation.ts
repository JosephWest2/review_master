import type { Comparison, Item, Side, Target } from "./api";
import type { Drawing } from "./drawings";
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
  headAnchor?: number;
  headOffset?: number;
  active?: {
    side: Side;
    line: number;
    column: number;
    lastColumn?: number;
    offset: number;
    headLine?: number;
    // Its old number, if the line is unchanged.
    old?: number;
    // The text of a line in the new file, in the middle of the lines around it.
    around?: (string | undefined)[];
    marker?: boolean;
  };
}
export interface Place extends Comparison {
  item?: string;
  itemJump?: boolean;
  range?: { index: number; side: Side; first: number; last: number };
  // Where the reader was when an amendment changed the item, or another layout
  // was chosen. Opening the file again could otherwise take another of its
  // ranges for theirs.
  kept?: Place["range"];
  target?: Target;
  position?: Position;
  // Opens at the first change of the file.
  firstChange?: boolean;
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
  // The match of Find that the reader was at.
  match?: { side: string; line: number; column: number };
  scrolled?: { line: number; into: number; drawings?: Drawing[] };
}

export function itemPlace(snapshot: Comparison, item: Item): Place {
  return { ...snapshot, item: item.id, target: item.target };
}

export function link(): Partial<Place> {
  const exploration_id = /^#explore=([a-f0-9]{64})$/.exec(location.hash)?.[1];
  if (exploration_id) return { exploration_id };
  const match = /^\/r\/(rv_[a-f0-9]+)(?:\/([a-zA-Z0-9_-]+))?$/.exec(
    location.pathname,
  );
  return match ? { review_id: match[1], item: match[2] } : {};
}

// The history entry of the place on screen. Another one is current on the
// launcher, while Back is loading and after it has failed.
let entry: string | undefined;
export const isCurrent = () => !!entry && history.state?.entry === entry;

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
}
// Save what became of the place on screen, in its own entry only.
export function update(place: Place) {
  if (isCurrent()) remember(place, true);
}
// Back or Forward now shows its place. A typed address has no entry of ours.
export function returned(place: Place) {
  entry = history.state?.entry;
  if (!entry) remember(place, true);
}
// Leaving the page saves what was on screen beside the entry's own place. A
// reload, Back and Forward return to it.
export function leave(place: Place) {
  if (isCurrent()) history.replaceState({ ...history.state, left: place }, "");
}
