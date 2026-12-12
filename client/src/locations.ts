import { createSignal } from "solid-js";
import type { Comparison, Target } from "./api";
import type { Place } from "./navigation";

export interface Location {
  target: Target;
  column?: number;
  badge?: string;
  preview?: string;
  reason?: string;
  group?: string;
}

export interface LocationList {
  title: string;
  snapshot: Comparison;
  locations: Location[];
  status?: string;
  badge?: string;
  origin?: () => Place | undefined;
  more?: () => void;
}

// Producers can replace a streaming list without making each batch a history entry.
export function locationLists(
  visit: (snapshot: Comparison, location: Location, from?: Place) => void,
) {
  const [list, setList] = createSignal<LocationList>();
  const [earlier, setEarlier] = createSignal<LocationList[]>([]);
  const [index, setIndex] = createSignal(-1);
  function show(next?: LocationList) {
    const old = list();
    if (old?.locations.length)
      setEarlier([old, ...earlier().filter((x) => x !== next)].slice(0, 8));
    else setEarlier(earlier().filter((x) => x !== next));
    setIndex(-1);
    setList(next);
  }
  function select(i: number) {
    const current = list();
    if (!current?.locations[i]) return;
    setIndex(i);
    visit(current.snapshot, current.locations[i], current.origin?.());
  }
  function step(delta: number) {
    const length = list()?.locations.length;
    if (length)
      select(
        ((index() < 0 && delta < 0 ? 0 : index()) + delta + length) % length,
      );
  }
  return { list, earlier, index, show, update: setList, select, step };
}
export type Locations = ReturnType<typeof locationLists>;
