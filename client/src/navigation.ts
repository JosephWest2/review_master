import type { Comparison, Item, Side, Target } from "./api";
import type { Source } from "./viewer/target";

export interface Position {
  went?: Source;
  side: Side;
  line: number;
  offset?: number;
  left?: Partial<Record<Side, number>>;
  passive?: boolean;
  baseId?: string;
  headAnchor?: number;
  headOffset?: number;
  active?: {
    side: Side;
    line: number;
    column: number;
    lastColumn?: number;
    offset: number;
    headLine?: number;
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
  reading?: Pick<Item, "id" | "target">;
  changes?: boolean;
  split?: boolean;
  newOnly?: boolean;
  // Whether New only gave way to Split here. Only a place that was shown has
  // it. A new one shows its old lines.
  baseVisit?: boolean;
  badge?: string;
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

export function remember(place: Place, replace = false) {
  // Back and Forward deliberately return to the saved target.
  if (place.position?.passive)
    place = { ...place, position: { ...place.position, passive: false } };
  const url = !place.review_id
    ? `/#explore=${place.exploration_id}`
    : `/r/${place.review_id}${place.item ? `/${place.item}` : ""}`;
  if (replace) history.replaceState(place, "", url);
  else history.pushState(place, "", url);
}
