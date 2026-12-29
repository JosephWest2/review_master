import {
  createEffect,
  createSignal,
  on,
  onCleanup,
  onMount,
  Show,
  untrack,
} from "solid-js";
import { type Comparison, type Interval, request, type Side } from "./api";
import { behaviour } from "./behaviour";
import type { Command } from "./commands";
import {
  type Lists,
  type Location,
  type LocationList,
  sameSnapshot,
} from "./locations";
import type { Place } from "./navigation";
import { Keys } from "./Overlay";
import { openReference, reference } from "./reference";
import { renderExcerpt } from "./viewer/excerpt";
import { sameAttached, sameIndex, settled } from "./viewer/index-id";
import {
  attachedDefinition,
  type Badge,
  badges,
  type Destination,
  type Lookup,
  subject,
} from "./viewer/links";
import { type Page, query, Rows } from "./viewer/rows";
import { wordAt } from "./viewer/selection";
import {
  type CommandTarget,
  type Source,
  units,
  type Viewer,
} from "./viewer/target";
import "./follow.css";

// Parser references carry a position. Reuse text already in this viewer
// without fetching source pages for a list or retaining them in its history.
function cachedUse(rows: Rows | undefined, side: Side, target: Destination) {
  const page = rows?.page;
  if (!rows || !page) return;
  const path = side === "base" ? (page.previous ?? page.path) : page.path;
  if (path !== target.path) return;
  const text = rows.at(side, target.line)?.[side]?.text;
  if (text && text.length <= 1024) return text.trim();
}

function location(
  target: Destination,
  side: Side,
  badge: Badge,
  name: string,
  rows?: Rows,
): Location {
  const lines: Interval[] = [[target.line, target.line]];
  const use = badge === "scip_uses" || badge === "syntactic";
  const known = use
    ? (target.excerpt ?? target.signature ?? cachedUse(rows, side, target))
    : target.signature || target.container || name;
  const [text, setText] = createSignal(known ?? name);
  return {
    target: {
      path: target.path,
      ...(side === "base" ? { base_lines: lines } : { lines }),
    },
    get preview() {
      return text();
    },
    setPreview: known === undefined ? setText : undefined,
    reason: [target.container, target.changed && "Changed"]
      .filter(Boolean)
      .join(" · "),
    skipped: target.skipped,
    column: target.columns[0],
    lastColumn: target.columns[1],
    badge: badges[badge],
  };
}

// The lines of uses in files that are not loaded come after the list, and each
// takes the place of the name in its row. Without them the rows still work.
async function readUses(at: Comparison, side: Side, locations: Location[]) {
  const uses = locations.filter((use) => use.setPreview);
  if (!uses.length) return;
  const places = uses.map(({ target, column }) => {
    const [[line]] = target.lines ?? target.base_lines ?? [[0]];
    return { path: target.path, line, column };
  });
  const { lines } = await request<{ lines: (string | null)[] }>(
    "source_lines",
    { ...at, side, places },
  );
  for (const [i, { setPreview }] of uses.entries())
    if (lines[i]) setPreview?.(lines[i]);
}

interface Peek {
  snapshot: Comparison;
  location: Location;
  attachment: string | null;
  confirm?: LocationList["confirm"];
  origin: () => Place | undefined;
  side: Side;
  // The definition. The file is read from a few lines above it.
  line: number;
  rows: Rows;
  page: Page;
}
// Enough lines to fill Peek above the definition.
const above = 20;
// What Peek shows can be from another comparison than the reader's.
export interface Peeked {
  snapshot: Comparison;
  // The pointer has moved in it since it opened or the reader last jumped. A
  // Peek that opens under a resting pointer does not take the reader's keys.
  pointed: boolean;
}
type PeekWord = (target?: CommandTarget) => { source: Source } | undefined;
type Action = "definition" | "peek" | "references";

export function followCode(
  snapshot: () => Comparison,
  viewer: () => Viewer | undefined,
  lists: Lists,
  originFor: (column: number) => () => Place | undefined,
  visit: (at: Comparison, location: Location, from?: Place) => void,
  // The paths that this side's snapshot left out, such as submodules.
  omitted: (side: Side) => string[],
  searchAll: (name: string) => void,
  fail: (error: unknown) => void,
) {
  function incomplete(side: Side) {
    const [path, ...more] = omitted(side);
    if (!path) return "Index incomplete: some files were not read";
    return `Index incomplete without ${path}${more.length ? " and others" : ""}`;
  }
  const [peek, setPeek] = createSignal<Peek>();
  // Peek takes its room from the bottom of the code. Keep the line it was opened
  // from in view, and go back when it closes, unless the reader scrolled.
  let lifted:
    | { v: Viewer; code: Element; from: number; to: number }
    | undefined;
  const still = () =>
    lifted?.v === viewer() && lifted?.code.scrollTop === lifted?.to;
  function keepLine(v: Viewer, source: Source) {
    const code = document.querySelector(".code");
    const taken = document.querySelector<HTMLElement>(".peek")?.offsetHeight;
    const line = v.lineAt(source);
    if (!code || !taken || !line) return;
    const top = code.scrollTop;
    const bottom = top + code.clientHeight;
    const below = line.bottom - bottom;
    if (below <= 0 || line.top < top || line.top >= bottom + taken) return;
    const from = lifted && still() ? lifted.from : top;
    // The start of a wrapped line that is taller than the pane stays.
    code.scrollTop = Math.ceil(top + Math.min(below, line.top - top));
    lifted = { v, code, from, to: code.scrollTop };
  }
  createEffect(() => {
    if (peek()) return;
    if (lifted && untrack(still)) lifted.code.scrollTop = lifted.from;
    lifted = undefined;
  });
  // The last jump before the pointer last moved or pressed, if that was in
  // Peek. What moves under a pointer at rest is not pointed at.
  let pointedAfter: number | undefined;
  function track({ target }: PointerEvent) {
    const inPeek = target instanceof Element && target.closest(".peek");
    pointedAfter = inPeek ? lists.jumped() : undefined;
  }
  document.addEventListener("pointermove", track, true);
  document.addEventListener("pointerdown", track, true);
  onCleanup(() => {
    document.removeEventListener("pointermove", track, true);
    document.removeEventListener("pointerdown", track, true);
  });
  function peeked(): Peeked | undefined {
    const shown = peek();
    return (
      shown && {
        snapshot: shown.snapshot,
        pointed: pointedAfter === lists.jumped(),
      }
    );
  }
  const [message, setMessage] = createSignal("");
  let task: AbortController | undefined;

  const [delay, setDelay] = createSignal<number>();
  const cardDelay = () =>
    behaviour("viewer.hover_cards") ? delay() : undefined;
  createEffect(() => viewer()?.signatureDelay(cardDelay()));
  let generation = 0;
  let previousDelay = 0;
  const setting = "viewer.signature_delay_ms";
  async function settings() {
    const current = ++generation;
    setDelay(undefined);
    try {
      const { settings } = await request<{ settings: { value: number }[] }>(
        "get_setting",
        { setting },
      );
      if (current === generation) previousDelay = settings[0].value;
    } catch (error) {
      if (current === generation) throw error;
    } finally {
      if (current === generation) setDelay(previousDelay);
    }
  }
  function moved() {
    task?.abort();
    task = undefined;
    setMessage("");
  }
  function close() {
    moved();
    setPeek();
  }
  // The reader's links, if this is what the reader shows. The indexes of
  // another comparison say nothing about it.
  function linksOf(at: Comparison) {
    const rows = viewer()?.rows;
    return rows && sameSnapshot(at, subject(rows.input))
      ? rows.links
      : undefined;
  }
  // The rows of an index that is gone are not shown as current. What the
  // parser left out can change at any time, and closes nothing.
  function compare(list: LocationList, id: string | null) {
    const pin = lists.find(list);
    if (!pin || list.attachment === undefined) return;
    if (sameAttached(list.attachment, id)) return;
    lists.close(pin);
    setMessage(
      `The index changed. Look up ${list.usage ?? list.definition} again.`,
    );
  }
  // The reader's links tell of the changes in its own comparison while a list
  // is open. Ask about the others, and about one from history.
  function check() {
    peek()?.rows.links.invalidate();
    for (const pin of lists.pins()) {
      const list = pin.list();
      if (!list?.source || list.attachment === undefined) continue;
      const { path, side } = list.source;
      request<Record<Side, string>>("navigation", {
        ...list.snapshot,
        path,
        side,
        action: "attached",
      })
        .then((ids) => compare(list, ids[side]))
        .catch(() => {}); // Each use of a row checks again.
    }
  }
  createEffect(on(lists.recalled, check, { defer: true }));
  createEffect(
    on(viewer, (v) => {
      close();
      if (!v) return;
      const links = v.rows.links;
      links.attachmentChanged = (side, id) => {
        for (const pin of lists.pins()) {
          const list = pin.list();
          if (list?.source?.side !== side || linksOf(list.snapshot) !== links)
            continue;
          if (sameIndex(list.attachment, id))
            list.attachment = settled(list.attachment, id);
          else compare(list, id);
        }
        const current = peek();
        if (current?.side !== side || linksOf(current.snapshot) !== links)
          return;
        if (!sameAttached(current.attachment, id)) setPeek();
      };
      onCleanup(() => {
        links.attachmentChanged = undefined;
      });
    }),
  );
  createEffect(() => {
    viewer()?.holdPreview(
      lists
        .pins()
        .flatMap((p) => p.list()?.source ?? [])
        .filter((s) => !s.excerpt),
    );
  });
  onCleanup(close);

  // Peek replaces whatever Peek shows. A stale index never fills it.
  async function showPeek(
    at: Comparison,
    found: Location,
    side: Side,
    origin: () => Place | undefined,
    attachment: string | null,
    signal: AbortSignal,
    confirm?: LocationList["confirm"],
  ) {
    const [[line]] = found.target.base_lines ?? found.target.lines ?? [[1]];
    const rows = new Rows({
      ...query(at, found.target, { layout: "unified", changes_only: false }),
      [side === "base" ? "base_lines" : "lines"]: [
        [Math.max(1, line - above), line],
      ],
    });
    const page = await rows.ready;
    if (!signal.aborted && page[side].lines) await rows.destination(side, line);
    // The links of a file say nothing before they load, or on a side it lacks.
    const id = linksOf(at)?.attachment(side);
    if (signal.aborted || (id !== undefined && !sameAttached(id, attachment)))
      return;
    // Its cards come from the index that found the definition.
    rows.links.attachmentChanged = (changed, id) => {
      if (changed === side && peek()?.rows === rows)
        if (!sameAttached(attachment, id)) setPeek();
    };
    pointedAfter = undefined;
    setPeek({
      snapshot: at,
      location: found,
      origin,
      side,
      line,
      rows,
      page,
      attachment,
      confirm,
    });
  }

  // The mounted excerpt can change without changing the origin of a list.
  function anchor(list?: LocationList) {
    const source = list?.source;
    if (!list || !source) return;
    if (!source.excerpt) return sameSnapshot(list.snapshot, snapshot());
    const shown = peek();
    if (
      shown &&
      shown.location.target.path === source.path &&
      shown.side === source.side &&
      sameSnapshot(list.snapshot, shown.snapshot)
    )
      return shown;
  }

  // A row under the pointer, or focused, is the place g and v act on.
  function chosenRow(row?: HTMLElement) {
    const pin = lists.command();
    if (!row || !pin?.panel?.contains(row)) return;
    const list = pin.list();
    const index = Number(row.dataset.index);
    const found = list?.locations[index];
    if (found && found.status !== "unverified")
      return { pin, list, index, found };
  }

  async function follow(
    action: Action = "definition",
    pointed?: PeekWord,
    prior?: Omit<LocationList, "locations">,
    stop?: AbortSignal,
  ): Promise<boolean | undefined> {
    const aim = viewer()?.commandTarget(!prior && action !== "references");
    const chosen = chosenRow(aim?.row);
    if (chosen) {
      const { list, index, found } = chosen;
      if (action === "definition") return chosen.pin.select(index);
      if (!(await chosen.pin.holds())) return;
      moved();
      const controller = new AbortController();
      task = controller;
      const side = found.target.base_lines ? "base" : "head";
      const attachment = list.attachment ?? null;
      const origin = list.origin ?? (() => undefined);
      try {
        await showPeek(
          list.snapshot,
          found,
          side,
          origin,
          attachment,
          controller.signal,
          list.confirm,
        );
        // Peek takes its room from the code and can push the name out.
        chosen.pin.pinned.wants = "row";
      } catch (e) {
        if (!controller.signal.aborted) fail(e);
      } finally {
        if (task === controller) task = undefined;
      }
      return;
    }
    let excerpt = prior?.source ?? pointed?.(aim)?.source;
    if (
      !excerpt &&
      !aim?.clicked &&
      !lists.pointed() &&
      (peeked()?.pointed || document.querySelector(".peek .excerpt:hover"))
    ) {
      moved();
      setMessage("Point at a name in Peek.");
      return;
    }
    const v = viewer();
    // The pointer can cross other names on its way to the card. A command
    // issued over the card still belongs to the name that opened it.
    const list = excerpt || aim?.clicked ? undefined : lists.command()?.list();
    if (list?.source) {
      const { side, line, columns } = list.source;
      // Its name can be in Peek, in another comparison or out of view. The
      // list still knows which one it is.
      if (
        list.source.excerpt ||
        !anchor(list) ||
        !v?.nameRect(list.source) ||
        !v.restoreName(side, line, columns[0])
      )
        excerpt = list.source;
    }
    // A Peek can be in another file, even on the other side of the comparison.
    // Only the main viewer's target can use its cached links and preview.
    const saved = prior ?? (excerpt && list);
    const shown = peek();
    const point = excerpt ? undefined : v?.target();
    const target = excerpt ?? point;
    if (!v || !target) return;
    const { path, side } = target;
    const cell =
      point?.cell ??
      saved?.source ??
      (shown?.location.target.path === path && shown.side === side
        ? shown.rows.at(side, excerpt?.line ?? 0)?.[side]
        : undefined);
    if (!cell) return;
    const from = excerpt && (saved ?? shown);
    const at = from?.snapshot ?? snapshot();
    const { link, column, complete } = point
      ? v.rows.links.name(point)
      : { link: undefined, column: excerpt?.columns[0] ?? 1, complete: false };
    const preview = point && v.takePreview(column);
    if (complete && !link && !(point && v.rows.links.leftOut(side))) {
      close();
      setMessage("Point at a name or use the arrow keys to select one.");
      return;
    }
    const uses = action === "references";
    if (excerpt) moved();
    else {
      // The name stays under the pointer while this looks it up.
      const was = lifted;
      lifted = undefined;
      close();
      if (action === "peek") lifted = was;
    }
    let opening: LocationList | undefined;
    const language = (point ? v : shown)?.rows.page?.[side].language;
    const origin = from?.origin ?? originFor(column);
    const describe = (columns?: Interval) => {
      const name =
        columns && "text" in cell
          ? cell.text.slice(
              units(cell.text, columns[0]),
              units(cell.text, columns[1] + 1),
            )
          : (saved?.usage ??
            saved?.definition ??
            // The index does not have this file.
            ("text" in cell
              ? wordAt(cell.text, units(cell.text, column), false, language)
                  ?.word
              : undefined) ??
            "");
      return {
        snapshot: at,
        origin,
        usage: uses ? name : undefined,
        definition: uses ? undefined : name,
        source:
          excerpt ?? (columns && { path, side, line: cell.line, columns }),
        title: [uses ? "Where used" : "Definitions", name, side]
          .filter(Boolean)
          .join(" · "),
      };
    };
    const controller = new AbortController();
    task = controller;
    const signal = stop
      ? AbortSignal.any([controller.signal, stop])
      : controller.signal;
    const input = {
      ...at,
      path,
      side,
      line: cell.line,
      column,
      action: uses ? "references" : "definition",
    };
    const links = linksOf(at);
    const lookup = async () => {
      // A new attachment can reach the file before a previous request's
      // first page arrives. Retry that page against the new index.
      for (;;) {
        const before = links?.attachment(side);
        const result = await request<Lookup>(
          "navigation",
          { ...input, offset: 0 },
          signal,
        );
        if (signal.aborted || !links) return result;
        const after = links.attachment(side);
        if (sameIndex(result.attachment, after)) {
          links.answered(side, result.attachment);
          return result;
        }
        if (before === after) {
          // The page still holds links of an index it does not know to be old.
          // A read already under way is left to finish.
          if (links.loaded(side)) links.invalidate();
          return result;
        }
      }
    };
    try {
      let result: Lookup;
      // Pin the card before awaiting the rest of the index. Any choices
      // already on screen stay available to click while it finishes.
      const partial =
        !uses && link?.provisional && link.answer.kind === "matches"
          ? link.answer
          : undefined;
      if ((uses && !prior) || partial) {
        const start = describe(
          excerpt?.columns ??
            link?.columns ??
            (point && v.rows.links.occurrence(point)?.columns),
        );
        opening = {
          ...start,
          pending: controller,
          badge: partial && badges[partial.badge],
          locations:
            partial?.targets.map((target) =>
              location(target, side, partial.badge, start.definition ?? ""),
            ) ?? [],
          status: uses ? "Finding uses…" : "Partial results",
        };
        task = undefined;
        lists.show(opening, preview);
      }
      if (!uses && point) {
        const current = await v.rows.links.definition(
          side,
          cell.line,
          column,
          signal,
        );
        if (signal.aborted) return;
        if (!current) {
          setMessage("Point at a name or use the arrow keys to select one.");
          return;
        }
        // Hover is local. A precise jump needs the server's current inputs.
        result =
          attachedDefinition(current.answer) ||
          current.answer.kind === "external" ||
          (current.answer.kind === "matches" && current.answer.preview)
            ? await lookup()
            : current;
      } else result = await lookup();
      let retry = 125;
      while (result.pending && !signal.aborted) {
        await new Promise((resolve) => setTimeout(resolve, retry));
        if (signal.aborted) return;
        retry = Math.min(1500, retry * 2);
        result = await lookup();
      }
      if (signal.aborted) return;
      if (prior && sameAttached(prior.attachment, result.attachment))
        return true;
      setMessage("");
      const description = describe(
        result.columns ??
          link?.columns ??
          excerpt?.columns ??
          (point && v.rows.links.occurrence(point)?.columns),
      );
      const name = description.usage ?? description.definition ?? "";
      const answer = result.answer;
      // Recheck a pinned choice at its original name. On a mismatch, show
      // the new answer instead of visiting a destination from the old list.
      const { attachment } = result;
      const confirm =
        attachment && "badge" in answer && answer.badge.startsWith("scip")
          ? (stop?: AbortSignal) =>
              follow(
                uses ? "references" : "definition",
                undefined,
                { ...description, attachment },
                stop,
              )
          : undefined;
      // The uses can be in the files that the index does not have.
      const offer =
        uses && result.incomplete && name
          ? { side, run: () => searchAll(name) }
          : undefined;
      if (uses && answer.kind !== "matches") {
        if (opening)
          lists.replace(opening, {
            ...description,
            attachment: result.attachment,
            locations: [],
            status: result.incomplete
              ? `${incomplete(side)} · No uses found`
              : "No uses found",
            search: offer,
          });
        else setMessage("No uses found");
        return;
      }
      if (answer.kind !== "matches" && opening) {
        const pin = lists.find(opening);
        if (pin) {
          pin.update({ ...opening, pending: undefined });
          lists.close(pin);
        }
      }
      if (answer.kind === "jump") {
        const found = location(answer.target, side, answer.badge, name);
        if (action !== "peek") {
          if (excerpt) setPeek();
          visit(at, found, origin());
          return;
        }
        await showPeek(at, found, side, origin, attachment, signal, confirm);
        if (point && peek() && !signal.aborted)
          keepLine(v, {
            path,
            side,
            line: cell.line,
            columns: [column, column],
          });
      } else if (answer.kind === "matches") {
        const { badge } = answer;
        // The excerpt or a recalled list can be from a different revision.
        const cachedRows = () =>
          sameSnapshot(snapshot(), at) ? viewer()?.rows : undefined;
        const cached = cachedRows();
        const rows = answer.targets.map((t) =>
          location(t, side, badge, name, cached),
        );
        const limited = result.incomplete ? incomplete(side) : "";
        let list: LocationList = {
          ...description,
          attachment,
          confirm,
          badge:
            badge === "scip_uses" || badge === "scip"
              ? undefined
              : badges[badge],
          locations: rows,
          search: rows.length ? undefined : offer,
          status: [
            limited,
            !rows.length && (uses ? "No uses found" : "No matches"),
            !uses && answer.truncated && "Top matches only",
          ]
            .filter(Boolean)
            .join(" · "),
        };
        // An attached index's uses continue with the parser's in the files
        // it does not cover. Those rows carry the parser's badge.
        let pageBadge = badge;
        async function more() {
          if (!lists.find(list) || !list.more) return;
          const loading = { ...list, more: undefined, status: "Loading…" };
          lists.replace(list, loading);
          try {
            const result = await request<Lookup>("navigation", {
              ...input,
              offset: list.locations.length,
            });
            links?.answered(side, result.attachment);
            if (
              result.pending ||
              result.answer.kind !== "matches" ||
              !sameIndex(loading.attachment, result.attachment) ||
              (result.answer.badge !== pageBadge &&
                !(
                  pageBadge === "scip_uses" &&
                  result.answer.badge === "syntactic"
                ))
            ) {
              list = {
                ...loading,
                status: "Index changed. Run Where used again.",
              };
            } else {
              const next = result.answer;
              pageBadge = next.badge;
              const cached = cachedRows();
              const rows = next.targets.map((t) => {
                const row = location(t, side, next.badge, name, cached);
                // The list has no badge, so mark the parser's rows.
                if (badge !== next.badge)
                  row.reason = [row.badge, row.reason]
                    .filter(Boolean)
                    .join(" · ");
                return row;
              });
              readUses(at, side, rows).catch(() => {});
              list = {
                ...list,
                attachment: settled(loading.attachment, result.attachment),
                status: limited,
                locations: list.locations.concat(rows),
                more: next.truncated ? more : undefined,
              };
            }
          } catch (e) {
            list = { ...list, status: String(e), more };
          }
          lists.replace(loading, list);
        }
        if (uses && answer.truncated) list.more = more;
        if (opening) {
          lists.replace(opening, list);
        } else lists.show(list, preview);
        if (uses) readUses(at, side, rows).catch(() => {});
      } else if (answer.kind === "external") {
        const none = "No definition in the attached index";
        if (result.type && !uses) {
          const type = location(result.type, side, "scip", name);
          lists.show(
            {
              ...description,
              attachment,
              heading: "Its type",
              locations: [type],
              status: none,
            },
            preview,
          );
        } else setMessage([answer.origin || name, none].join(" · "));
      } else if (answer.kind === "outside") {
        const card = reference(answer.reference);
        if (!uses && !result.incomplete && !result.pending && card?.source) {
          await openReference(card.source, card, action === "peek", signal);
          return;
        }
        setMessage(
          [
            "Defined outside this repository",
            answer.statement,
            answer.path && `${answer.path}:${answer.line}`,
          ]
            .filter(Boolean)
            .join(" · "),
        );
      } else {
        setMessage(
          [
            uses ? "No uses found" : "No definition found",
            result.incomplete && incomplete(side),
          ]
            .filter(Boolean)
            .join(" · "),
        );
      }
    } catch (e) {
      if (!signal.aborted) {
        setMessage("");
        const pin = opening && lists.find(opening);
        if (pin) lists.close(pin);
        fail(e);
      }
    } finally {
      if (task === controller) {
        task = undefined;
      }
    }
  }

  const commands = (pointed: PeekWord): Command[] => [
    {
      id: "definition",
      enabled: !!viewer(),
      run: () => follow("definition", pointed),
    },
    {
      id: "peek",
      enabled: !!viewer(),
      run: () => follow("peek", pointed),
    },
    {
      id: "uses",
      enabled: !!viewer(),
      run: () => follow("references", pointed),
    },
    {
      id: "close",
      name: "Close definition",
      enabled: !!peek() || !!message() || !!task,
      run: () => {
        const inside = document.activeElement?.closest(".peek");
        close();
        if (inside) viewer()?.focus();
      },
    },
  ];
  const [cut, setCut] = createSignal(false);
  function mount(host: HTMLElement, shown: Peek) {
    setCut(false);
    const { rows, page, side, line, location } = shown;
    const { column, lastColumn = column } = location;
    const abort = new AbortController();
    onCleanup(() => abort.abort());
    const excerpt = renderExcerpt(host, rows, page, {
      side,
      line,
      columns: column && lastColumn ? [column, lastColumn] : undefined,
      marked: (line) => {
        const aim = viewer()?.commandTarget();
        return !!aim?.peek && !aim.clicked && aim.peek.intersectsNode(line);
      },
      listed: (line, column) =>
        lists.pins().some((pin) => {
          const list = pin.list();
          const source = list?.source;
          if (!source?.excerpt || source.line !== line || !anchor(list))
            return false;
          return source.columns[0] <= column && column <= source.columns[1];
        }),
      fail,
      cut: setCut,
      signal: abort.signal,
    });
    createEffect(() => excerpt.setDelay(cardDelay()));
  }
  function about({ location, page, side, line }: Peek) {
    if (location.skipped) return "too large to index";
    if (page.notices.includes("Large")) return "too large to display";
    if (page.notices.includes("Binary")) return "cannot display binary content";
    return page[side].lines ? `line ${line}` : "empty file";
  }
  const Panel = () => (
    <>
      <Show when={message()}>
        <div role="status" class="followMessage">
          {message()}
        </div>
      </Show>
      <Show when={peek()} keyed>
        {(shown) => {
          const { snapshot: at, location, origin, side, confirm } = shown;
          return (
            <section
              class="peek"
              data-area="second-pane"
              aria-label="Peek definition"
              data-path={location.target.path}
              data-side={side}
            >
              <div class="locationHeader">
                <span class="provenance">{location.badge}</span>
                <strong class="cut" title={location.target.path}>
                  {location.target.path}
                </strong>
                <small>
                  {side} · {about(shown)}
                  {cut() && " · too tall to show to its end"}
                </small>
                <div class="spacer" />
                <button
                  type="button"
                  class="link"
                  onClick={async () => {
                    if (confirm && !(await confirm())) return;
                    close();
                    visit(at, location, origin());
                  }}
                >
                  Open definition
                </button>
                <button
                  type="button"
                  onClick={() => {
                    close();
                    viewer()?.focus();
                  }}
                >
                  <Keys id="close" />
                  Close
                </button>
              </div>
              <div
                class="excerpt"
                style={{ "--shown": behaviour("viewer.peek_lines") }}
                ref={(el) => onMount(() => mount(el, shown))}
              />
            </section>
          );
        }}
      </Show>
    </>
  );
  return {
    commands,
    anchor,
    peeked,
    waits: () => !!task,
    Panel,
    follow,
    moved,
    close,
    check,
    settings,
    setting,
  };
}
