import type { Comparison, Item, Side, Target } from "./api";

export interface Position {
  side: Side;
  line: number;
  offset?: number;
  left?: number;
}
export interface Place extends Comparison {
  item?: string;
  target?: Target;
  position?: Position;
}

export function itemPlace(snapshot: Comparison, item: Item): Place {
  return { ...snapshot, item: item.id, target: item.target };
}

export function link(): Partial<Place> {
  const match = /^\/r\/(rv_[a-f0-9]+)(?:\/([a-zA-Z0-9_-]+))?$/.exec(
    location.pathname,
  );
  return match ? { review_id: match[1], item: match[2] } : {};
}

export function remember(place: Place, replace = false) {
  const url = `/r/${place.review_id}${place.item ? `/${place.item}` : ""}`;
  if (replace) history.replaceState(place, "", url);
  else history.pushState(place, "", url);
}
