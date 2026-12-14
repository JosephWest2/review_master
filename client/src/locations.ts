import { createEffect, createMemo, createSignal } from "solid-js";
import type { Comparison, Interval, Side, Target } from "./api";
import type { MarkdownEvent } from "./Markdown";
import type { Place } from "./navigation";
import type { Viewer } from "./viewer/target";

export interface Location {
  target: Target;
  column?: number;
  lastColumn?: number;
  badge?: string;
  preview?: string;
  reason?: string;
  group?: string;
  status?: "found" | "corrected" | "unverified";
  narration?: string;
  events?: MarkdownEvent[];
}

export interface LocationList {
  title: string;
  snapshot: Comparison;
  locations: Location[];
  status?: string;
  badge?: string;
  origin?: () => Place | undefined;
  source?: { path: string; side: Side; line: number; columns: Interval };
  more?: () => void;
  by?: string;
  tour?: boolean;
  titleEvents?: MarkdownEvent[];
}

// Producers can replace a streaming list without making each batch a history entry.
export function locationLists(
  checkedId: () => string | undefined,
  visit: (snapshot: Comparison, location: Location, from?: Place) => void,
) {
  const [list, setList] = createSignal<LocationList>();
  const [earlier, setEarlier] = createSignal<LocationList[]>([]);
  const [cursor, setCursor] = createSignal(-1);
  // Find and Go to Line can also move the code under an open list.
  // Only explicit jumps should move the panel, never ordinary scrolling.
  const [jumped, setJumped] = createSignal(0);
  function jump(viewer: Viewer, ...to: Parameters<Viewer["jump"]>) {
    viewer.jump(...to);
    setJumped((n) => n + 1);
  }
  // Search has a streaming cursor. An agent list follows the checked
  // target actually opened, including Back, Forward and cancelled jumps.
  const index = createMemo(() => {
    const current = list();
    if (!current?.by) return cursor();
    const id = checkedId();
    return id
      ? current.locations.findIndex((p) => p.target.checked?.id === id)
      : -1;
  });
  // F8 can keep stepping during a load or after looking elsewhere.
  // Returning to a stop in history resumes stepping from that stop.
  createEffect(() => {
    if (list()?.by && index() >= 0) setCursor(index());
  });
  function show(next?: LocationList) {
    const old = list();
    if (old?.locations.length)
      setEarlier([old, ...earlier().filter((x) => x !== next)].slice(0, 8));
    else setEarlier(earlier().filter((x) => x !== next));
    setCursor(-1);
    setList(next);
  }
  function select(i: number) {
    const current = list();
    if (!current?.locations[i] || current.locations[i].status === "unverified")
      return;
    setCursor(i);
    visit(current.snapshot, current.locations[i], current.origin?.());
  }
  function step(delta: number) {
    const entries = list()?.locations ?? [];
    let i = cursor() < 0 && delta < 0 ? 0 : cursor();
    for (let n = 0; n < entries.length; n++) {
      i = (i + delta + entries.length) % entries.length;
      if (entries[i].status !== "unverified") return select(i);
    }
  }
  return {
    list,
    earlier,
    index,
    show,
    update: setList,
    select,
    step,
    jump,
    jumped,
  };
}
export type Locations = ReturnType<typeof locationLists>;
