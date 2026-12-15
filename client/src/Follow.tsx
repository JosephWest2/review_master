import {
  createEffect,
  createSignal,
  on,
  onCleanup,
  onMount,
  Show,
} from "solid-js";
import { type Comparison, type Interval, request, type Side } from "./api";
import type { Command } from "./commands";
import type { Location, LocationList, Locations } from "./locations";
import type { Place, Position } from "./navigation";
import { openReference, reference } from "./reference";
import {
  type Badge,
  badges,
  type Destination,
  type Lookup,
} from "./viewer/links";
import { renderCode } from "./viewer/render";
import { type Page, Rows } from "./viewer/rows";
import { units, type Viewer } from "./viewer/target";
import "./follow.css";

function location(
  target: Destination,
  side: Side,
  badge: Badge,
  name: string,
): Location {
  const lines: Interval[] = [[target.line, target.line]];
  return {
    target: {
      path: target.path,
      ...(side === "base" ? { base_lines: lines } : { lines }),
    },
    preview:
      target.signature ??
      [name, `column ${target.columns[0]}`].filter(Boolean).join(" · "),
    reason: [target.container, target.changed && "Changed"]
      .filter(Boolean)
      .join(" · "),
    column: target.columns[0],
    lastColumn: target.columns[1],
    badge: badges[badge],
  };
}

interface Peek {
  location: Location;
  origin: () => Place | undefined;
  side: Side;
  at: Comparison;
  code?: Viewer;
  position?: Position;
  active: boolean;
  rows: Rows;
  page: Page;
  controller: AbortController;
}

// The file tree, split layout and zoom all affect the available code width.
// Only narrow a wrapped reader if the target can keep its screen position
// even before the new heights have been measured.
function placePeek(
  pane: HTMLElement,
  main: Viewer,
  wrap: boolean,
  line: number,
) {
  const area = pane.parentElement;
  const page = main.rows.page;
  if (!area || !page) return;
  const split = page.comparison && main.rows.input.layout === "split";
  let docked = false;
  let width: number, height: number;
  const place = () => {
    width = area.clientWidth;
    height = area.clientHeight;
    const rem = parseFloat(getComputedStyle(document.documentElement).fontSize);
    const wide = width / 2 >= (split ? 52 : 34) * rem;
    if (wide === docked) return;
    if (wide && wrap) {
      const at = main.position()?.active;
      if (!at) return;
      const row = main.rows.loaded(at.side, at.line);
      const y = -at.offset;
      if (
        row === undefined ||
        y < 0 ||
        row * line < y - 1 ||
        (page.total - row) * line < height - y - 1
      )
        return;
    }
    main.pin();
    docked = wide;
    pane.classList.toggle("docked", docked);
  };
  place();
  const observer = new ResizeObserver(place);
  observer.observe(area);
  onCleanup(() => {
    observer.disconnect();
    if (docked) main.pin();
  });
  return () => area.clientWidth !== width || area.clientHeight !== height;
}
type Action = "definition" | "peek" | "references";

export function followCode(
  snapshot: () => Comparison,
  viewer: () => Viewer | undefined,
  lists: Locations,
  originFor: (column: number) => () => Place | undefined,
  visit: (at: Comparison, location: Location, from?: Place) => void,
  fail: (error: unknown) => void,
) {
  const [peek, setPeek] = createSignal<Peek>();
  const [reading, setReading] = createSignal<Viewer>();
  const [message, setMessage] = createSignal("");
  let task: AbortController | undefined;
  const [delay, setDelay] = createSignal<number>();
  createEffect(() => viewer()?.signatureDelay(delay()));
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
    peek()?.controller.abort();
    setPeek();
  }
  function dismiss() {
    close();
    viewer()?.focus();
  }
  // Layouts rebuild the main reader. Reuse the same source pages and
  // restore the independent viewport when it is ready again.
  function preserve() {
    const item = peek();
    if (!item?.code) return;
    item.position = item.code.position();
    item.active = !!reading();
  }
  createEffect(on(viewer, moved));
  onCleanup(close);

  async function follow(action: Action = "definition") {
    close();
    const v = viewer(),
      point = v?.target();
    if (!v || !point) return;
    const at = snapshot();
    const { cell, path, side } = point;
    const { link, column, incomplete, complete, pending } =
      v.rows.links.name(point);
    const origin = originFor(column);
    const uses = action === "references";
    const controller = new AbortController();
    task = controller;
    const { signal } = controller;
    const input = {
      ...at,
      path,
      side,
      line: cell.line,
      column,
      action: uses ? "references" : "definition",
    };
    const lookup = (offset = 0) =>
      request<Lookup>("navigation", { ...input, offset }, signal);
    try {
      let result: Lookup;
      if (!uses && !pending && link && link.answer.kind !== "name_only") {
        result = {
          answer: link.answer,
          pending: false,
          incomplete: !!incomplete,
        };
      } else if (complete && !link) {
        setMessage("Point at a name or use the arrow keys to select one.");
        return;
      } else {
        result = await lookup();
        let retry = 125;
        while (result.pending && !signal.aborted) {
          setMessage("Indexing this snapshot…");
          await new Promise((resolve) => setTimeout(resolve, retry));
          if (signal.aborted) return;
          retry = Math.min(1500, retry * 2);
          result = await lookup();
        }
      }
      if (signal.aborted) return;
      setMessage("");
      const columns = result.columns ?? link?.columns;
      const name = columns
        ? cell.text.slice(
            units(cell.text, columns[0]),
            units(cell.text, columns[1] + 1),
          )
        : "";
      const answer = result.answer;
      if (answer.kind === "jump") {
        const found = location(answer.target, side, answer.badge, name);
        if (action !== "peek") {
          visit(at, found, origin());
          return;
        }
        const rows = new Rows(
          {
            ...at,
            ...found.target,
            source_side: side,
            layout: "unified",
            changes_only: false,
          },
          signal,
        );
        const page = await rows.ready;
        if (signal.aborted) return;
        // From here the pane owns page loads. Leaving the pointing name
        // must no longer cancel them.
        task = undefined;
        setPeek({
          location: found,
          origin,
          side,
          at,
          active: true,
          rows,
          page,
          controller,
        });
      } else if (answer.kind === "matches") {
        const rows = answer.targets.map((t) =>
          location(t, side, answer.badge, name),
        );
        const limited = result.incomplete ? "Index incomplete" : "";
        let list: LocationList = {
          snapshot: at,
          origin,
          source: columns && { path, side, line: cell.line, columns },
          title: [uses ? "Where used" : "Definitions", name, side]
            .filter(Boolean)
            .join(" · "),
          badge: badges[answer.badge],
          locations: rows,
          status: [
            limited,
            !rows.length && (uses ? "No uses found" : "No matches"),
            !uses && answer.truncated && "Top matches only",
          ]
            .filter(Boolean)
            .join(" · "),
        };
        async function more() {
          if (lists.list() !== list || !list.more) return;
          list = { ...list, more: undefined, status: "Loading…" };
          lists.update(list);
          try {
            const result = await request<Lookup>("navigation", {
              ...input,
              offset: list.locations.length,
            });
            if (lists.list() !== list) return;
            if (result.pending || result.answer.kind !== "matches") {
              list = {
                ...list,
                status: "Index changed. Run Where used again.",
              };
            } else {
              const next = result.answer;
              list = {
                ...list,
                status: limited,
                locations: list.locations.concat(
                  next.targets.map((t) => location(t, side, next.badge, name)),
                ),
                more: next.truncated ? more : undefined,
              };
            }
          } catch (e) {
            if (lists.list() !== list) return;
            list = { ...list, status: String(e), more };
          }
          lists.update(list);
        }
        if (uses && answer.truncated) list.more = more;
        task = undefined;
        lists.show(list);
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
            result.incomplete && "Index incomplete",
          ]
            .filter(Boolean)
            .join(" · "),
        );
      }
    } catch (e) {
      if (!signal.aborted) {
        setMessage("");
        fail(e);
      }
    } finally {
      if (task === controller) task = undefined;
    }
  }

  const commands = (): Command[] => [
    {
      name: "Go to definition",
      key: "g",
      enabled: !!viewer() && !reading(),
      run: () => follow(),
    },
    {
      name: "Peek definition",
      key: "v",
      enabled: !!viewer() && !reading(),
      run: () => follow("peek"),
    },
    {
      name: "Where used",
      key: "w",
      enabled: !!viewer() && !reading(),
      run: () => follow("references"),
    },
    {
      name: "Close definition",
      key: "Escape",
      enabled: !!peek() || !!message() || !!task,
      run: dismiss,
    },
  ];
  function Definition(props: { peek: Peek; main: Viewer; wrap: boolean }) {
    const { location, origin, side, at, position, rows, page, controller } =
      props.peek;
    let pane!: HTMLElement, host!: HTMLDivElement, marks!: HTMLDivElement;
    onMount(() => {
      const line = parseFloat(getComputedStyle(host).lineHeight);
      const resizing = placePeek(pane, props.main, props.wrap, line);
      const context = Math.min(2, Math.floor(host.clientHeight / (4 * line)));
      const code = renderCode(host, marks, rows, page, {
        openingScale: devicePixelRatio,
        wrap: props.wrap,
        position,
        // Only the chosen side is present, so each row is one source line.
        start: position
          ? position.line - 1
          : Math.max(0, page.offset - context),
        active: position
          ? (position.active?.line ?? position.line) - 1
          : page.offset,
        column: location.column,
        lastColumn: location.lastColumn,
        fail: (error) => {
          if (!controller.signal.aborted) fail(error);
        },
      });
      createEffect(() => code.signatureDelay(delay()));
      // Keyboard movement and selection belong to the last reader used.
      // Pointing here must never run a command on the name behind it.
      const area = pane.parentElement;
      let pointer: { x: number; y: number } | undefined;
      // Docking can move Peek over a stationary mouse without delivering
      // a pointer event. Never run a command on the newly covered source.
      const placement = new ResizeObserver(() => {
        if (!pointer) return;
        const under = document.elementFromPoint(
          pointer.x / devicePixelRatio,
          pointer.y / devicePixelRatio,
        );
        if (pane.contains(under)) setReading(code);
      });
      placement.observe(pane);
      function activate(event: Event) {
        if (!(event.target instanceof Element)) return;
        // Closing a modal restores the old focus, which can be in the
        // other reader. Keep the last reader chosen by the user.
        if (
          event instanceof FocusEvent &&
          event.relatedTarget instanceof Element &&
          event.relatedTarget.closest("dialog")
        )
          return;
        if (!area?.contains(event.target)) {
          if (event instanceof PointerEvent) pointer = undefined;
          return;
        }
        // Expanding a window under a stationary mouse can send a move
        // before resize. Neither reader has its new row geometry yet.
        if (
          event instanceof PointerEvent &&
          event.type === "pointermove" &&
          !event.buttons &&
          !event.movementX &&
          !event.movementY &&
          resizing?.()
        ) {
          event.stopPropagation();
          return;
        }
        if (event instanceof PointerEvent)
          pointer = {
            x: event.clientX * devicePixelRatio,
            y: event.clientY * devicePixelRatio,
          };
        if (pane.contains(event.target)) setReading(code);
        else if (event.target.closest(".code")) setReading();
      }
      // A responsive sidebar can briefly cover both readers while the
      // window shrinks. A leave alone does not mean the mouse moved.
      const events = ["focusin", "pointermove", "pointerdown"];
      for (const event of events)
        document.addEventListener(event, activate, true);
      pane.addEventListener("pointerenter", activate);
      props.peek.code = code;
      if (props.peek.active) {
        // Find owns input even if its reader is still being rebuilt.
        if (!document.activeElement?.closest(".findBar")) code.focus();
        setReading(code);
      }
      onCleanup(() => {
        placement.disconnect();
        pane.removeEventListener("pointerenter", activate);
        for (const event of events)
          document.removeEventListener(event, activate, true);
        props.peek.code = undefined;
        code.destroy();
        setReading();
      });
    });
    return (
      <section class="peek" aria-label="Peek definition" ref={pane}>
        <div class="locationHeader">
          <span class="provenance">{location.badge}</span>
          <div class="peekTarget">
            <strong class="cut" title={location.target.path}>
              {location.target.path}
            </strong>
            <small>
              {side} · line {page.offset + 1}
            </small>
          </div>
          <button
            type="button"
            class="link"
            onClick={() => {
              close();
              visit(at, location, origin());
            }}
          >
            Open definition
          </button>
          <button type="button" onClick={dismiss}>
            <kbd>Esc</kbd> Close
          </button>
        </div>
        <div class="canvas">
          <div
            class="code"
            role="listbox"
            aria-label="Definition source"
            tabindex="0"
            ref={host}
          />
          <div class="marks" ref={marks} aria-hidden="true" />
        </div>
      </section>
    );
  }
  const Panel = (props: { wrap: boolean }) => (
    <>
      <Show when={message()}>
        <div role="status" class="followMessage">
          {message()}
        </div>
      </Show>
      <Show when={peek()} keyed>
        {(item) => (
          <Show when={viewer()} keyed>
            {(main) => <Definition peek={item} main={main} wrap={props.wrap} />}
          </Show>
        )}
      </Show>
    </>
  );
  return {
    commands,
    reading,
    Panel,
    follow,
    moved,
    preserve,
    close,
    settings,
    setting,
  };
}
