import {
  batch,
  createEffect,
  createSignal,
  onCleanup,
  untrack,
} from "solid-js";
import { lastOf, reads, steps } from "./active";
import type { Comparison, Side, Target } from "./api";
import { behaviour } from "./behaviour";
import type { MarkdownEvent } from "./Markdown";
import type { Place } from "./navigation";
import type { Preview, Source } from "./viewer/target";
import type { Pinned } from "./viewer/usage";

export interface Location {
  skipped?: boolean;
  target: Target;
  column?: number;
  lastColumn?: number;
  badge?: string;
  preview?: string;
  // The match of a search in the preview, from one character to before another.
  match?: [number, number];
  // Set while the preview is only the name.
  setPreview?: (text: string) => void;
  reason?: string;
  group?: string;
  status?: "found" | "corrected" | "unverified";
  problem?: string;
  narration?: string;
  events?: MarkdownEvent[];
}

export interface LocationList {
  title: string;
  snapshot: Comparison;
  locations: Location[];
  status?: string;
  badge?: string;
  /** What the places are, if not definitions of the name. */
  heading?: string;
  // Has the results of a search in all files.
  searched?: boolean;
  origin?: () => Place | undefined;
  usage?: string;
  definition?: string;
  attachment?: string | null;
  confirm?: (stop?: AbortSignal) => Promise<boolean | undefined>;
  source?: Source;
  pending?: AbortController;
  more?: () => void;
  // Looks for the name as text, when the index does not know all files.
  search?: { run: () => void; side: Side };
  by?: string;
  tour?: boolean;
  titleEvents?: MarkdownEvent[];
}

// Each list owns its cursor and the preview taken from hover.
function single(
  checkedId: () => string | undefined,
  visit: (snapshot: Comparison, location: Location, from?: Place) => void,
) {
  const [list, update] = createSignal<LocationList>();
  // A row that is chosen again comes into view again.
  const [cursor, put] = createSignal(-1, { equals: false });
  // The row at the cursor is only chosen, and the next step opens it.
  const [chosen, setChosen] = createSignal(false);
  function setCursor(i: number, only = false) {
    batch(() => {
      setChosen(only);
      put(i);
    });
  }
  let preview: Preview | undefined;
  const pinned: Pinned = {};
  function takePreview() {
    const current = preview;
    preview = undefined;
    return current;
  }
  const index = () => {
    const current = list();
    if (!current?.by) return cursor();
    const id = checkedId();
    return id
      ? current.locations.findIndex((p) => p.target.checked?.id === id)
      : -1;
  };
  // Whether the rows still hold. Closing the list in the meantime, or choosing
  // again, gives up on the row that asked.
  let checking: AbortController | undefined;
  function leave() {
    checking?.abort();
    checking = undefined;
  }
  async function holds() {
    leave();
    const confirm = list()?.confirm;
    if (!confirm) return true;
    checking = new AbortController();
    const { signal } = checking;
    return !!(await confirm(signal)) && !signal.aborted;
  }
  async function select(i: number): Promise<undefined> {
    const current = list();
    if (!current?.locations[i] || current.locations[i].status === "unverified")
      return;
    if (!(await holds())) return;
    current.pending?.abort();
    setCursor(i);
    pinned.wants = "row";
    visit(current.snapshot, current.locations[i], current.origin?.());
  }
  function step(delta: number) {
    steps();
    if (delta > 0 && chosen()) return select(cursor());
    const entries = list()?.locations ?? [];
    let i = cursor() < 0 && delta < 0 ? 0 : cursor();
    for (let n = 0; n < entries.length; n++) {
      i = (i + delta + entries.length) % entries.length;
      if (entries[i].status !== "unverified") return select(i);
    }
  }
  function choose(delta: number) {
    const last = (list()?.locations.length ?? 0) - 1;
    if (last >= 0)
      setCursor(Math.max(0, Math.min(cursor() + delta, last)), true);
  }
  return {
    panel: undefined as HTMLElement | undefined,
    pinned,
    list,
    update,
    index,
    // Unlike `index`, says nothing when the list only gets more rows.
    cursor,
    setCursor,
    chosen,
    choose,
    step,
    select,
    holds,
    leave,
    load(next?: LocationList, card?: Preview) {
      preview = card;
      pinned.wants = "list";
      setCursor(-1);
      update(next);
    },
    takePreview,
  };
}

// Producers can replace a streaming list without making each batch a history entry.
export function locationLists(
  checkedId: () => string | undefined,
  visit: (snapshot: Comparison, location: Location, from?: Place) => void,
) {
  const [earlier, setEarlier] = createSignal<LocationList[]>([]);
  // How often a list was called back from history.
  const [recalled, setRecalled] = createSignal(0);
  // Invalidate older Find requests as soon as a jump starts. Wait until
  // its row has been painted before measuring the space for the list.
  let sequence = 0;
  let opened = 0;
  const [landed, setLanded] = createSignal(0);
  function beginJump() {
    reads();
    const id = ++sequence;
    return () => setLanded(id);
  }
  // Find, a line number and a change are places to read, even under a list.
  function seek() {
    for (const { pinned } of pins()) pinned.wants ??= "place";
  }
  // Jump completion and history belong to the reader, including jumps from older pins.
  const slot = () => ({
    ...single(checkedId, visit),
    earlier,
    landed,
    show,
    rows: () => behaviour("viewer.usage_rows"),
  });
  type Slot = ReturnType<typeof slot>;
  const regular = slot();
  const [pins, setPins] = createSignal<Slot[]>([]);
  const newest = () => pins().at(-1) ?? regular;
  const active = () => {
    const last = lastOf(pins().map((pin) => pin.panel));
    return pins().find((pin) => last && pin.panel === last) ?? newest();
  };
  createEffect(() => {
    if (regular.list()?.by && regular.index() >= 0)
      regular.setCursor(regular.index());
  });
  function retire(pin: Slot, next?: LocationList) {
    const old = pin.list();
    old?.pending?.abort();
    setEarlier((saved) => {
      const rest = saved.filter((x) => x !== next && x !== old);
      return old?.locations.length && !old.pending
        ? [old, ...rest].slice(0, behaviour("viewer.earlier_lists"))
        : rest;
    });
  }
  createEffect(() => {
    const most = behaviour("viewer.earlier_lists");
    setEarlier((saved) => saved.slice(0, most));
  });
  function close(pin: Slot) {
    pin.leave();
    retire(pin);
    setPins((all) => all.filter((p) => p !== pin));
  }
  function trim() {
    while (pins().length > behaviour("viewer.pin_limit")) close(pins()[0]);
  }
  createEffect(trim);
  onCleanup(() => {
    for (const pin of pins()) pin.list()?.pending?.abort();
  });
  function show(next?: LocationList, card?: Preview) {
    batch(() => {
      if (next && untrack(earlier).includes(next)) setRecalled((n) => n + 1);
      if (!next?.origin) {
        for (const pin of pins()) close(pin);
        retire(regular, next);
        regular.load(next);
        return;
      }
      if (regular.list()) {
        retire(regular);
        regular.load();
      }
      const pin =
        pins().find((p) => {
          const list = p.list();
          return (
            list &&
            sameSource(list.source, next.source) &&
            sameSnapshot(list.snapshot, next.snapshot)
          );
        }) ?? slot();
      retire(pin, next);
      pin.pinned.order = ++opened;
      pin.load(next, card);
      setPins((all) => [...all.filter((p) => p !== pin), pin]);
      trim();
    });
  }
  // Back and Forward can lead to a row. The next step goes on from there.
  function returned({ target, position }: Place) {
    const at = position?.active;
    const same = (l: Location) =>
      l.target.path === target?.path &&
      (l.target.base_lines ? "base" : "head") === at?.side &&
      (l.target.base_lines ?? l.target.lines)?.[0]?.[0] === at.line;
    for (const list of [...pins(), regular]) {
      const rows = list.list()?.by ? undefined : list.list()?.locations;
      if (!rows) continue;
      // A line can have several, and the pointer can have been elsewhere on it.
      const exact = rows.findIndex((l) => same(l) && l.column === at?.column);
      const i = exact < 0 ? rows.findIndex(same) : exact;
      if (i >= 0) list.setCursor(i);
    }
  }
  const find = (list: LocationList) => pins().find((p) => p.list() === list);
  // More uses can finish after its list has moved into history. Update
  // only that entry, even if another list is now open at the same name.
  function replace(previous: LocationList, next: LocationList) {
    const pin = find(previous);
    if (pin) pin.update(next);
    else
      setEarlier((saved) =>
        saved.map((item) => (item === previous ? next : item)),
      );
  }
  return {
    ...regular,
    pins,
    active,
    // The list that the keys for a name are for, which is right under the pointer
    // or is active while no code is.
    command: () =>
      pins().find((pin) => pin.panel?.matches(":hover")) ??
      (pins().length && !document.querySelector(".code:hover")
        ? active()
        : undefined),
    find,
    close,
    replace,
    recalled,
    returned,
    list: () => newest().list(),
    step: (delta: number) => active().step(delta),
    beginJump,
    seek,
    jumped: () => sequence,
  };
}
export function sameSnapshot(a: Comparison, b: Comparison) {
  return JSON.stringify(a) === JSON.stringify(b);
}
export function sameSource(
  a?: LocationList["source"],
  b?: LocationList["source"],
) {
  return (
    a &&
    b &&
    a.pane === b.pane &&
    a.path === b.path &&
    a.side === b.side &&
    a.line === b.line &&
    a.columns[0] === b.columns[0]
  );
}
export type Lists = ReturnType<typeof locationLists>;
export type Locations = ReturnType<Lists["active"]>;
