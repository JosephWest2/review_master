import {
  batch,
  createEffect,
  createMemo,
  createSignal,
  type JSX,
  on,
  onCleanup,
  onMount,
  Show,
  untrack,
} from "solid-js";
import { type Comparison, request, type Side } from "./api";
import { behaviour } from "./behaviour";
import { Code, openRows, type Status } from "./Code";
import { type Command, tip } from "./commands";
import { Divider, secondHeight, secondWidth } from "./Divider";
import { type Location, sameSnapshot } from "./locations";
import type { Place, Position } from "./navigation";
import { Keys } from "./Overlay";
import { column } from "./viewer/paint";
import { textAround } from "./viewer/place";
import type { Page, Query } from "./viewer/rows";
import type { Pane, Viewer } from "./viewer/target";
import "./second.css";

// A place that was opened in the second pane, and where the reader is in it.
interface Entry {
  path: string;
  side: Side;
  line: number;
  badge?: string;
  skipped?: boolean;
  position: Position;
  // The content it was opened with. In another one its line can be elsewhere.
  id?: string;
  marked: boolean;
}

const outside = "Range is outside the file";
const idle = () => {};
const contentOf = (page: Page, side: Side) =>
  (side === "base" ? page.before : page.after)?.id;

const inputOf = (
  at: Comparison,
  { path, side, line, marked }: Entry,
): Query => ({
  ...at,
  path,
  layout: side,
  changes_only: false,
  [side === "base" ? "base_lines" : "lines"]: marked
    ? [[line, line]]
    : undefined,
});

// Both panes fit beside each other when each has room for this many columns of
// code, and for its line numbers.
const columns = 70;
const numbers = 90;

// The second pane has the same code view as the main one, for one side of a file
// of the snapshot that the main one shows. It has a history of its own.
export function secondPane(
  snapshot: () => Comparison,
  scope: () => string,
  main: () => Viewer | undefined,
  focusMain: () => void,
  wrap: () => boolean,
  offline: () => boolean,
  follow: () => void,
  moved: () => void,
  visit: (at: Comparison, location: Location) => void,
  fail: (error: unknown) => void,
) {
  const [shown, setShown] = createSignal<{ at: Comparison; entry: Entry }>();
  const [viewer, setViewer] = createSignal<Viewer>();
  const [page, setPage] = createSignal<Page>();
  const [status, setStatus] = createSignal<Status>({ text: "" });
  const [entries, setEntries] = createSignal<Entry[]>([]);
  const [index, setIndex] = createSignal(0);

  // The pane that the keys act in: the one the pointer last moved in, until the
  // main one goes somewhere. Turning the wheel counts as moving it. What moves
  // under a pointer at rest is not pointed at. The Comment button, and the line
  // in the footer, go by the last pane that was pressed, scrolled or used by key,
  // because the pointer crosses other code on its way to a button.
  let pointed: Pane = "main";
  const [used, setUsed] = createSignal<Pane>("main");
  const paneAt = (target: EventTarget | null) => {
    const surface =
      target instanceof Element && target.closest(".readingSurface");
    if (!surface) return;
    return surface.closest(".secondPane") ? "second" : "main";
  };
  function point({ target }: PointerEvent) {
    pointed = paneAt(target) ?? pointed;
  }
  function usePane(pane: Pane) {
    pointed = pane;
    setUsed(pane);
  }
  function use({ target }: Event) {
    const pane = paneAt(target);
    if (pane) usePane(pane);
  }
  // A touchpad goes on after the fingers left it. Only the start of a turn chooses
  // the pane, so that a jump meanwhile keeps the keys.
  let turned: { pane?: Pane; at: number } = { at: Number.NEGATIVE_INFINITY };
  function wheel(e: WheelEvent) {
    // With Ctrl it zooms.
    if (e.ctrlKey) return;
    const last = turned;
    turned = { pane: paneAt(e.target), at: e.timeStamp };
    if (turned.pane !== last.pane || turned.at - last.at > 200) use(e);
  }
  function tab({ key }: KeyboardEvent) {
    if (key === "Tab" && document.activeElement?.matches(".code"))
      usePane(paneAt(document.activeElement) ?? "main");
  }
  document.addEventListener("pointermove", point, true);
  document.addEventListener("pointerdown", use, true);
  document.addEventListener("wheel", wheel, { capture: true, passive: true });
  document.addEventListener("keyup", tab, true);
  const toMain = () => usePane("main");
  const active = (button = false): Pane =>
    shown() && (button ? used() : pointed) === "second" ? "second" : "main";
  const aimed = (button = false) =>
    active(button) === "second" ? viewer() : main();
  // Text that is marked counts wherever the pointer is, for what acts on lines.
  // A press marks in one pane only.
  const reading = (button = false) =>
    [main(), viewer()].find((v) => v?.marks() && v.marked()) ?? aimed(button);

  // The keys that move in the code of a pane.
  const keysOf = (reader?: Pick<Viewer, "commands">): Command[] =>
    (reader?.commands() ?? []).map((command) => ({
      ...command,
      run: () => {
        setUsed(active());
        command.run();
      },
    }));

  // Only the newest of several openings counts.
  let turn = 0;
  // Where the reader is now, for when they come back to it.
  function keep() {
    const position = viewer()?.position();
    const entry = shown()?.entry;
    if (entry && position) entry.position = position;
  }
  // Its rows are read before it takes the place of what the pane shows.
  async function open(
    at: Comparison,
    found: Location,
    signal: AbortSignal,
    current: () => boolean,
  ) {
    const { target, badge, skipped, column = 1, lastColumn } = found;
    const side = target.base_lines ? "base" : "head";
    const [[line]] = target.base_lines ?? target.lines ?? [[1]];
    const active = { side, line, column, lastColumn } as const;
    const entry: Entry = {
      path: target.path,
      side,
      line,
      badge,
      skipped,
      position: { side, line, active },
      marked: true,
    };
    const mine = ++turn;
    const rows = openRows(inputOf(at, entry));
    const page = await rows.ready;
    const stale = () => signal.aborted || mine !== turn || !current();
    if (stale()) return;
    entry.id = contentOf(page, side);
    if (!sameSnapshot(at, snapshot())) {
      // The place is from another version. The line is found again by the text
      // around it.
      if (side === "head") {
        await rows.ensure(line - 11, line + 10);
        const around = textAround(rows, line);
        Object.assign(entry.position, {
          headId: page.after?.id,
          baseId: page.before?.id,
          around,
          active: { ...active, around },
        });
      }
      if (stale()) return;
    }
    keep();
    const last = entries()[index()];
    const again =
      last?.path === entry.path && last.side === side && last.line === line;
    batch(() => {
      setEntries((all) =>
        [...all.slice(0, index() + (again ? 0 : 1)), entry].slice(-50),
      );
      setIndex(entries().length - 1);
      if (sameSnapshot(at, snapshot())) setShown({ at, entry });
    });
    if (!sameSnapshot(at, snapshot())) await bring(entry);
  }
  // Shows an entry in the version that the main pane shows.
  async function bring(entry: Entry) {
    const mine = ++turn;
    const at = snapshot();
    const read = (entry: Entry) =>
      openRows(inputOf(at, entry)).ready.then(
        (page) => contentOf(page, entry.side) === entry.id,
        // The pane says itself what else is wrong, such as a file that is gone.
        (e) => e.message !== outside,
      );
    let next = entry;
    if (entry.marked && !(await read(entry))) {
      next = { ...entry, marked: false };
      await read(next);
    }
    if (mine !== turn) return;
    // The reader can have scrolled meanwhile.
    const position =
      (shown()?.entry === entry && viewer()?.position()) || entry.position;
    next = { ...next, position };
    batch(() => {
      setEntries((all) => all.map((e) => (e === entry ? next : e)));
      setShown({ at, entry: next });
    });
  }
  createEffect(
    on(
      snapshot,
      () => {
        const entry = untrack(shown) && untrack(entries)[untrack(index)];
        if (entry) void bring(entry);
      },
      { defer: true },
    ),
  );
  // The lines wrap at the place where the reader is.
  const [wraps, setWraps] = createSignal(untrack(wrap));
  createEffect(
    on(
      wrap,
      (on) => {
        keep();
        batch(() => {
          setWraps(on);
          setShown((now) => now && { ...now });
        });
      },
      { defer: true },
    ),
  );
  function step(by: number) {
    const entry = entries()[index() + by];
    if (!entry) return;
    keep();
    setIndex(index() + by);
    void bring(entry);
  }
  function close() {
    turn++;
    batch(() => {
      setShown();
      setEntries([]);
      setIndex(0);
    });
    toMain();
  }
  function closeAndRead() {
    close();
    focusMain();
  }

  // It is there again after a reload of the page, and closes with its repository.
  const [load] = performance.getEntriesByType(
    "navigation",
  ) as PerformanceNavigationTiming[];
  const reloaded = load?.type !== "navigate";
  const saved = "rvw.second";
  function save() {
    keep();
    const entry = shown() && entries()[index()];
    try {
      if (entry)
        sessionStorage.setItem(saved, JSON.stringify([scope(), entry]));
      else sessionStorage.removeItem(saved);
    } catch {
      // Without storage a reload only closes it.
    }
  }
  window.addEventListener("pagehide", save);
  createEffect(
    on(scope, (now, before) => {
      if (before) close();
      if (before || !now || !reloaded) return;
      try {
        const last = JSON.parse(sessionStorage.getItem(saved) ?? "[]");
        const [from, entry]: [string?, Entry?] = last;
        if (from !== now || !entry) return;
        setEntries([entry]);
        void bring(entry);
      } catch {
        // Not a place.
      }
    }),
  );

  const [room, setRoom] = createSignal({ width: 0, letter: 8 });
  const place = createMemo(() => {
    const chosen = behaviour("viewer.second_pane");
    if (chosen !== "auto") return chosen;
    const { width, letter } = room();
    return width >= 2 * (columns * letter + numbers) ? "right" : "bottom";
  });
  async function move() {
    const value = place() === "right" ? "bottom" : "right";
    try {
      await request("change_settings", {
        changes: [{ key: "viewer.second_pane", value }],
      });
    } catch (e) {
      fail(e);
    }
  }

  const changed = () => {
    const now = shown();
    const here = page();
    if (!now?.entry.id || !here) return false;
    const id = contentOf(here, now.entry.side);
    return !!id && id !== now.entry.id;
  };
  // The line that was opened, or the first one in view once it is out of view.
  function openInMain() {
    const now = shown();
    if (!now) return;
    const { path, side, marked, position } = now.entry;
    let { line } = now.entry;
    const v = viewer();
    if (!marked || (v && v.inView(side, line) === undefined))
      line = (v?.position() ?? position).line;
    const key = side === "base" ? "base_lines" : "lines";
    const active = marked && line === now.entry.line && position.active;
    visit(now.at, {
      target: { path, [key]: [[line, line]] },
      column: active ? active.column : undefined,
      lastColumn: active ? active.lastColumn : undefined,
    });
  }
  const commands = (): Command[] => [
    { id: "move_second_pane", enabled: !!shown(), run: () => void move() },
    {
      id: "close_second_pane",
      enabled: !!shown(),
      run: closeAndRead,
    },
  ];
  // Back and Forward with the pointer over this pane are its own.
  const steps = (): Command[] => [
    { id: "back", name: "Back in the second pane", run: () => step(-1) },
    { id: "forward", name: "Forward in the second pane", run: () => step(1) },
  ];

  function about() {
    const now = shown();
    if (!now) return "";
    const { side, line, skipped, marked } = now.entry;
    const here = page();
    return [
      here?.comparison && side,
      skipped ? "too large to index" : marked && `line ${line}`,
    ]
      .filter(Boolean)
      .join(" · ");
  }
  const codePlace = createMemo((): Place | undefined => {
    const now = shown();
    if (!now) return;
    const { path, side, line, marked, position } = now.entry;
    return {
      ...now.at,
      target: { path },
      position,
      range: marked ? { index: 0, side, first: line, last: line } : undefined,
    };
  });
  const Pane = () => (
    <section
      class="secondPane"
      data-area="second-pane"
      aria-label="Second pane"
      data-path={shown()?.entry.path}
      data-side={shown()?.entry.side}
    >
      <Show when={place()} keyed>
        {(at) => (
          <Divider
            size={at === "right" ? secondWidth : secondHeight}
            label={`Second pane ${at === "right" ? "width" : "height"}`}
            fail={fail}
          />
        )}
      </Show>
      <div class="secondHead bar">
        <button
          type="button"
          aria-label="Back in the second pane"
          disabled={!index()}
          onClick={() => step(-1)}
        >
          ←
        </button>
        <button
          type="button"
          aria-label="Forward in the second pane"
          disabled={index() + 1 >= entries().length}
          onClick={() => step(1)}
        >
          →
        </button>
        <strong class="cut" title={shown()?.entry.path}>
          <bdi dir="ltr">{shown()?.entry.path}</bdi>
        </strong>
        <small>{about()}</small>
        <Show when={shown()?.entry.badge}>
          {(badge) => <span class="provenance">{badge()}</span>}
        </Show>
        <div class="spacer" />
        <button
          type="button"
          class="link"
          aria-label="Open in main pane"
          title="Open in main pane"
          onClick={openInMain}
        >
          Open<span class="wide">&nbsp;in main pane</span>
        </button>
        <button
          type="button"
          title={tip("Move the second pane", "move_second_pane")}
          onClick={() => void move()}
        >
          {place() === "right" ? "Move below" : "Move right"}
        </button>
        <button type="button" onClick={closeAndRead}>
          <Keys id="close_second_pane" first />
          Close
        </button>
      </div>
      <Code
        pane="second"
        place={codePlace() as Place}
        input={(() => {
          const now = shown();
          return now && inputOf(now.at, now.entry);
        })()}
        badge={changed() ? "Changed since you opened it" : undefined}
        oldComments=""
        offline={offline()}
        empty={false}
        renamed={async () => undefined}
        onward={() => ""}
        wrap={wraps()}
        rendered={false}
        viewer={setViewer}
        editorPath={idle}
        openLink={idle}
        say={idle}
        source={setPage}
        report={(now) =>
          setStatus({ ...now, text: now.text && `second pane · ${now.text}` })
        }
        display={idle}
        expand={idle}
        takeFocus={() => false}
        fail={fail}
        ready={idle}
        landed={idle}
        follow={follow}
        moved={moved}
        pressed={() => main()?.clearMark()}
        beginJump={() => idle}
      />
    </section>
  );
  // The main pane and this one. The line that is read in the main one stays where
  // it is while the space between them changes. render.ts looks for the mark.
  const Panes = (props: { children: JSX.Element }) => {
    let panes!: HTMLDivElement;
    const measure = () => {
      const code = panes.querySelector<HTMLElement>(".code");
      const letter = (code && column(code).width) || 8;
      setRoom({ width: panes.clientWidth, letter });
    };
    onMount(() => {
      const observer = new ResizeObserver(measure);
      observer.observe(panes);
      document.addEventListener("rvw-font", measure);
      onCleanup(() => {
        observer.disconnect();
        document.removeEventListener("rvw-font", measure);
      });
    });
    let frame = 0;
    createEffect(
      on(
        () => [!!shown(), place(), secondWidth.value(), secondHeight.value()],
        () => {
          panes.dataset.steady = "";
          cancelAnimationFrame(frame);
          // The code is laid out at the end of the next frame.
          frame = requestAnimationFrame(() => {
            frame = requestAnimationFrame(() => {
              delete panes.dataset.steady;
            });
          });
        },
        { defer: true },
      ),
    );
    return (
      <div
        class="panes"
        ref={panes}
        data-place={shown() ? place() : undefined}
        style={{
          "--second-width": `${secondWidth.value()}%`,
          "--second-height": `${secondHeight.value()}%`,
        }}
      >
        <div class="mainPane">{props.children}</div>
        <Show when={shown()}>
          <Pane />
        </Show>
      </div>
    );
  };
  onCleanup(() => {
    document.removeEventListener("pointermove", point, true);
    document.removeEventListener("pointerdown", use, true);
    document.removeEventListener("wheel", wheel, true);
    document.removeEventListener("keyup", tab, true);
    window.removeEventListener("pagehide", save);
  });
  return {
    shown: () => shown()?.entry,
    // The snapshot that is on screen in it, which can be one behind for a moment.
    at: () => shown()?.at,
    viewer,
    page,
    active,
    aimed,
    reading,
    keysOf,
    status,
    toMain,
    open,
    close,
    commands,
    steps,
    Panes,
  };
}
export type Second = ReturnType<typeof secondPane>;
