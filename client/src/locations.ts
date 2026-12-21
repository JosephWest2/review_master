import { createEffect, createMemo, createSignal } from "solid-js";
import type { Comparison, Interval, Side, Target } from "./api";
import type { MarkdownEvent } from "./Markdown";
import type { Place } from "./navigation";
import type { Preview } from "./viewer/target";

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
  usage?: string;
  definition?: string;
  attachment?: string | null;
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
  let preview: Preview | undefined;
  function takePreview() {
    const current = preview;
    preview = undefined;
    return current;
  }
  const [earlier, setEarlier] = createSignal<LocationList[]>([]);
  const [cursor, setCursor] = createSignal(-1);
  // Invalidate older Find requests as soon as a jump starts. Wait until
  // its row has been painted before measuring the space for the list.
  let sequence = 0;
  const [landed, setLanded] = createSignal(0);
  // A jump that opens one of the list's results holds an open list still.
  // Any other cursor move does so only if it lands under the list.
  const [opened, setOpened] = createSignal(0);
  let opening = false;
  function beginJump() {
    const id = ++sequence;
    const result = opening;
    return () => {
      if (result) setOpened(id);
      setLanded(id);
    };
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
  function show(next?: LocationList, card?: Preview) {
    preview = card;
    const old = list();
    if (old?.locations.length)
      setEarlier([old, ...earlier().filter((x) => x !== next)].slice(0, 8));
    else setEarlier(earlier().filter((x) => x !== next));
    setCursor(-1);
    setList(next);
  }
  // More uses can finish after its list has moved into history. Update
  // only that entry, even if another list is now open at the same name.
  function replace(previous: LocationList, next: LocationList) {
    if (list() === previous) setList(next);
    else
      setEarlier((saved) =>
        saved.map((item) => (item === previous ? next : item)),
      );
  }
  function select(i: number) {
    const current = list();
    if (!current?.locations[i] || current.locations[i].status === "unverified")
      return;
    setCursor(i);
    opening = true;
    try {
      visit(current.snapshot, current.locations[i], current.origin?.());
    } finally {
      opening = false;
    }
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
    replace,
    takePreview,
    update: setList,
    select,
    step,
    beginJump,
    jumped: () => sequence,
    landed,
    opened,
  };
}
export type Locations = ReturnType<typeof locationLists>;
