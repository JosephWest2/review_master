import {
  createEffect,
  createSignal,
  on,
  onCleanup,
  Show,
  untrack,
} from "solid-js";
import { opens } from "./active";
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
import { openReference, reference } from "./reference";
import type { Second } from "./Second";
import { sameAttached, sameIndex, settled } from "./viewer/index-id";
import {
  attachedDefinition,
  type Badge,
  badges,
  type Destination,
  type Lookup,
  subject,
} from "./viewer/links";
import type { Rows } from "./viewer/rows";
import { wordAt } from "./viewer/selection";
import { type Pane, type Source, units, type Viewer } from "./viewer/target";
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

// "again" only goes on to a place that a list shows already.
type Action = "definition" | "second_pane" | "references" | "again";

export function followCode(
  snapshot: () => Comparison,
  viewer: () => Viewer | undefined,
  lists: Lists,
  second: Second,
  // The place that Back returns to, at this column if the name is in it.
  originFor: (column?: number) => () => Place | undefined,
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
  const panes = { main: viewer, second: second.viewer };
  const viewerOf = (source?: Source) => panes[source?.pane ?? "main"]();
  const [message, setMessage] = createSignal("");
  // The lookup under way, the pane that its name is in, and whether it goes on
  // when the pointer leaves the name. That gives up on a jump. The second pane
  // still opens, because the pointer is often on its way there. One that looks
  // `again` for a row of a list ends with that list.
  let task:
    | { control: AbortController; pane: Pane; stays: boolean; again: boolean }
    | undefined;
  function begin(pane: Pane, stays: boolean, again = false) {
    const control = new AbortController();
    task = { control, pane, stays, again };
    return control;
  }
  function end(control: AbortController) {
    if (task?.control === control) task = undefined;
  }

  const [delay, setDelay] = createSignal<number>();
  const cardDelay = () =>
    behaviour("viewer.hover_cards") ? delay() : undefined;
  createEffect(() => viewer()?.signatureDelay(cardDelay()));
  createEffect(() => second.viewer()?.signatureDelay(cardDelay()));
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
  function moved(pane: Pane) {
    if (!task || (task.pane === pane && !task.stays)) close();
  }
  function close() {
    task?.control.abort();
    task = undefined;
    setMessage("");
  }
  // The links of a pane, if this is what it shows. The indexes of another
  // comparison say nothing about it.
  function linksOf(at: Comparison, pane: Viewer | undefined = viewer()) {
    const rows = pane?.rows;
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
  for (const name of ["main", "second"] as const) {
    const pane = panes[name];
    const own = (list?: LocationList) =>
      (list?.source?.pane ?? "main") === name;
    createEffect(
      on(pane, (v) => {
        if (task?.pane === name) close();
        else if (name === "main") setMessage("");
        if (!v) return;
        const links = v.rows.links;
        links.attachmentChanged = (side, id) => {
          for (const pin of lists.pins()) {
            const list = pin.list();
            if (!own(list) || list?.source?.side !== side) continue;
            if (linksOf(list.snapshot, v) !== links) continue;
            if (sameIndex(list.attachment, id))
              list.attachment = settled(list.attachment, id);
            else compare(list, id);
          }
        };
        onCleanup(() => {
          links.attachmentChanged = undefined;
        });
      }),
    );
    createEffect(() => {
      pane()?.holdPreview(
        lists.pins().flatMap((p) => (own(p.list()) && p.list()?.source) || []),
      );
    });
  }
  // A list at a name in the second pane closes with that.
  createEffect(() => {
    if (second.shown()) return;
    for (const pin of untrack(lists.pins))
      if (pin.list()?.source?.pane) lists.close(pin);
  });
  onCleanup(close);

  // A stale index never fills the second pane.
  function show(
    at: Comparison,
    found: Location,
    attachment: string | null,
    signal: AbortSignal,
  ) {
    const side = found.target.base_lines ? "base" : "head";
    return second.open(at, found, signal, () => {
      // The links of a file say nothing before they load, or on a side it lacks.
      const id = linksOf(at)?.attachment(side);
      return id === undefined || sameAttached(id, attachment);
    });
  }

  // What a pane shows can change without changing the origin of a list. A list
  // has a place in it while its name is there.
  function anchor(list?: LocationList) {
    const source = list?.source;
    if (!list || !source) return;
    if (!source.pane) return sameSnapshot(list.snapshot, snapshot());
    const at = second.at();
    const shown = second.shown();
    return (
      !!at &&
      sameSnapshot(list.snapshot, at) &&
      shown?.path === source.path &&
      shown.side === source.side
    );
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

  // A list of definitions that is on screen for this name has been read, so asking
  // again goes to the row that it marks, or to its first.
  function listedRow(
    at: Comparison,
    source: Omit<Source, "columns">,
    column: number,
  ) {
    const pin = lists.pins().find((p) => {
      const list = p.list();
      const s = list?.source;
      return (
        list?.definition !== undefined &&
        !list.pending &&
        !!p.panel?.checkVisibility() &&
        !p.panel.inert &&
        s?.pane === source.pane &&
        s?.path === source.path &&
        s.side === source.side &&
        s.line === source.line &&
        s.columns[0] <= column &&
        column <= s.columns[1] &&
        sameSnapshot(list.snapshot, at)
      );
    });
    const list = pin?.list();
    const index = Math.max(0, pin?.cursor() ?? 0);
    const found = list?.locations[index];
    if (pin && list && found) return { pin, list, index, found };
  }
  async function goTo(
    { pin, list, index, found }: NonNullable<ReturnType<typeof chosenRow>>,
    beside: boolean,
  ) {
    if (!beside) return pin.select(index);
    if (!(await pin.holds())) return;
    close();
    const controller = begin(list.source?.pane ?? "main", true);
    try {
      await show(
        list.snapshot,
        found,
        list.attachment ?? null,
        controller.signal,
      );
      // The pane takes its room from the code and can push the name out.
      pin.pinned.wants = "row";
    } catch (e) {
      if (!controller.signal.aborted) fail(e);
    } finally {
      end(controller);
    }
  }

  async function follow(
    action: Action = "definition",
    prior?: Omit<LocationList, "locations">,
    stop?: AbortSignal,
  ): Promise<boolean | undefined> {
    const aim = second
      .aimed()
      ?.commandTarget(!prior && action !== "references");
    const chosen = chosenRow(aim?.row);
    if (chosen) return goTo(chosen, action === "second_pane");
    // A name that no pane shows now. Its list still knows which one it is.
    let apart = prior?.source;
    let v = prior ? viewerOf(prior.source) : second.aimed();
    // The pointer can cross other names on its way to the card. A command
    // issued over the card still belongs to the name that opened it, unless the
    // keys went to another one since.
    const own = apart || aim?.clicked || aim?.named;
    const list = own ? undefined : lists.command()?.list();
    if (list?.source) {
      const { side, line, columns } = list.source;
      v = viewerOf(list.source);
      if (
        !anchor(list) ||
        !v?.nameRect(list.source) ||
        !v.restoreName(side, line, columns[0])
      )
        apart = list.source;
    }
    v ??= viewer();
    const saved = prior ?? (apart && list);
    const point = apart ? undefined : v?.target();
    const target = apart ?? point;
    if (!v || !target) return;
    const { path, side } = target;
    const cell = point?.cell ?? saved?.source;
    if (!cell) return;
    const pane = point && v === second.viewer() ? "second" : undefined;
    const at = saved?.snapshot ?? (pane && second.at()) ?? snapshot();
    const { link, column, complete } = point
      ? v.rows.links.name(point)
      : { link: undefined, column: apart?.columns[0] ?? 1, complete: false };
    if (!prior && action !== "references") {
      const { line } = cell;
      const listed = point && listedRow(at, { pane, path, side, line }, column);
      if (listed) return goTo(listed, action === "second_pane");
      if (action === "again") return;
    }
    const preview = point && v.takePreview(column);
    close();
    if (complete && !link && !(point && v.rows.links.leftOut(side))) {
      setMessage("Point at a name or use the arrow keys to select one.");
      return;
    }
    const uses = action === "references";
    let opening: LocationList | undefined;
    const language = point && v.rows.page?.[side].language;
    const origin = saved?.origin ?? originFor(pane ? undefined : column);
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
          apart ?? (columns && { pane, path, side, line: cell.line, columns }),
        title: [uses ? "Where used" : "Definitions", name, side]
          .filter(Boolean)
          .join(" · "),
      };
    };
    const controller = begin(
      pane ?? "main",
      action === "second_pane",
      !!prior,
    );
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
    const links = linksOf(at, v);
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
          apart?.columns ??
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
          apart?.columns ??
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
        if (action !== "second_pane") {
          visit(at, found, origin());
          return;
        }
        await show(at, found, attachment, signal);
      } else if (answer.kind === "matches") {
        const { badge } = answer;
        // A recalled list can be from a different revision.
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
          await openReference(
            card.source,
            card,
            action === "second_pane",
            signal,
          );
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
      end(controller);
    }
  }

  const commands = (): Command[] => [
    {
      id: "definition",
      enabled: !!viewer() || !!second.viewer(),
      run: () => follow("definition"),
    },
    {
      id: "second_pane",
      enabled: !!viewer() || !!second.viewer(),
      run: () => follow("second_pane"),
    },
    {
      id: "open",
      enabled: lists.pins().some((pin) => pin.list()?.definition),
      run: () => follow("again"),
    },
    {
      id: "uses",
      enabled: !!viewer() || !!second.viewer(),
      run: () => follow("references"),
    },
  ];
  const Status = () => (
    <Show when={message()}>
      <div role="status" class="followMessage" ref={(el) => opens(el, close)}>
        {message()}
      </div>
    </Show>
  );
  return {
    commands,
    anchor,
    viewerOf,
    waits: () => !!task,
    jumps: () => !!task && !task.again,
    Status,
    follow,
    moved,
    close,
    check,
    settings,
    setting,
  };
}
