import {
  createEffect,
  createMemo,
  createSignal,
  For,
  on,
  onCleanup,
  Show,
  untrack,
} from "solid-js";
import type { Comparison, Interval } from "./api";
import type { Command } from "./commands";
import type { Location, LocationList, Locations } from "./locations";
import { Markdown } from "./Markdown";
import { type Hit, search } from "./searchStream";
import type { Viewer } from "./viewer/target";

function LocationPanel(props: {
  locations: Locations;
  viewer: () => Viewer | undefined;
  close: () => void;
}) {
  const { locations: l } = props;
  let panel!: HTMLElement;
  let scroller!: HTMLDivElement;
  const source = createMemo(() => l.list()?.origin ?? l.list()?.snapshot);
  // Pick the other half of the code area on opening and after a jump.
  // Paging or moving the pointer over the list must not move its controls.
  function place(opening: boolean, jumped: boolean) {
    if (!panel.isConnected) return;
    const viewer = props.viewer();
    const target = viewer?.target();
    const area = panel.parentElement?.getBoundingClientRect();
    // The point lookup can finish before the file's links. Use its full
    // source range on opening, then the visited destination when stepping.
    const from = opening && l.index() < 0 ? l.list()?.source : undefined;
    const columns =
      from &&
      target &&
      from.path === target.path &&
      from.side === target.side &&
      from.line === target.cell.line
        ? from.columns
        : undefined;
    // If a full result fits below the Find card in the toolbar, we can
    // keep the entire wrapped match clear, even when it fills the pane.
    const card = panel.closest("main")?.querySelector(".findBar.pinned");
    const spare =
      area && card ? area.top - card.getBoundingClientRect().bottom : 0;
    // Measure the whole match first. Even without room in the toolbar,
    // the gap below the last wrap may be enough for a selected result.
    // One 28px result and the list's two borders. In a tight gap the
    // list insets shrink before any part of a fitting match is covered.
    // At fractional zoom a 1px border may occupy less than a CSS pixel.
    const style = getComputedStyle(panel);
    const minList =
      28 +
      Number.parseFloat(style.borderTopWidth) +
      Number.parseFloat(style.borderBottomWidth);
    let line =
      viewer &&
      target &&
      viewer.rect(target.row, columns, card ? Infinity : undefined);
    if (card && viewer && target && area && line && spare < minList) {
      const above = line.top - area.top;
      const below = area.bottom - line.bottom;
      if (Math.max(above, below) < minList) {
        // Only an explicit jump may move the source. Combine two small
        // gaps before falling back to the first wrap of a tall match.
        if (jumped && above + below >= minList) {
          viewer.makeRoom(above, below, minList);
          line = viewer.rect(target.row, columns, Infinity);
        }
        if (Math.max(line.top - area.top, area.bottom - line.bottom) < minList)
          line = viewer.rect(target.row, columns, 0);
      }
    }
    const above = line && area ? line.top - area.top : 0;
    const below = line && area ? area.bottom - line.bottom : 0;
    panel.classList.toggle("above", above > below);
    panel.classList.toggle(
      "overToolbar",
      spare >= minList && !!line && Math.max(above, below) < minList,
    );
    panel.style.setProperty("--toolbar-room", `${spare}px`);
    // Leave the whole line clear even when a short window or zoom
    // makes the normal panel taller than half the reading area.
    if (line && area)
      panel.style.setProperty("--room", `${Math.max(above, below)}px`);
    else panel.style.removeProperty("--room");
    if (card && jumped && l.index() < 0) reveal(0);
    else if (opening || l.index() >= 0) reveal(l.index());
  }
  // The banner resizes the code before a same-file jump. Measure once
  // the jump has painted its target and the list has its final height.
  createEffect(
    on([props.viewer, source, l.landed], ([, origin, landed], previous) => {
      const opening = !previous || previous[1] !== origin;
      // A jump in this viewer reports its arrival. Opening another
      // source instead mounts a new viewer at the chosen result.
      const jumped = previous
        ? previous[2] !== landed || previous[0] !== props.viewer()
        : l.index() >= 0;
      queueMicrotask(() => place(opening, jumped));
    }),
  );
  const [offset, setOffset] = createSignal(0);
  const first = () => Math.max(0, offset() - 4);
  const rows = () => l.list()?.locations ?? [];
  const visible = createMemo(() => rows().slice(first(), first() + 48));
  function reveal(index: number) {
    if (!scroller) return;
    if (index < 0) {
      scroller.scrollTop = 0;
      return;
    }
    const top = index * 28;
    const height = scroller.clientHeight;
    if (top < scroller.scrollTop || top + 28 > scroller.scrollTop + height)
      scroller.scrollTop = top - (height - 28) / 2;
    // With a tall header and only one row of space, the outer panel can
    // also scroll. Keep the choice visible without scrolling the reader.
    if (panel.scrollHeight > panel.clientHeight) {
      const box = panel.getBoundingClientRect();
      const y = scroller.getBoundingClientRect().top + top - scroller.scrollTop;
      if (y + 28 > box.bottom)
        panel.scrollTop += Math.ceil(y + 28 - box.bottom);
      else if (y < box.top) panel.scrollTop -= Math.ceil(box.top - y);
    }
  }
  createEffect(() => reveal(l.index()));
  return (
    <section
      ref={panel}
      class="locations"
      classList={{ navigationResults: !!l.list()?.origin }}
      aria-label="Location list"
    >
      <div class="locationHeader">
        <Show
          when={l.list()?.by}
          fallback={
            <strong class="cut" title={l.list()?.title}>
              {l.list()?.title}
            </strong>
          }
        >
          <strong class="cut">
            <Markdown
              text={l.list()?.title ?? ""}
              events={l.list()?.titleEvents}
            />
          </strong>
          <span class="cut">{l.list()?.by}</span>
        </Show>
        <span class="locationCount">
          {l.index() >= 0 ? `${l.index() + 1} / ` : ""}
          {rows().length}
        </span>
        <Show when={l.list()?.badge}>
          {(badge) => <span class="provenance">{badge()}</span>}
        </Show>
        <Show when={l.list()?.status}>
          <small>{l.list()?.status}</small>
        </Show>
        <Show when={l.list()?.more}>
          {(more) => (
            <button type="button" class="link" onClick={() => more()()}>
              More uses
            </button>
          )}
        </Show>
        <div class="spacer" />
        <Show when={l.earlier().length}>
          <select
            aria-label="Earlier lists"
            value=""
            onChange={(e) => {
              if (e.currentTarget.value)
                l.show(l.earlier()[Number(e.currentTarget.value)]);
              e.currentTarget.value = "";
            }}
          >
            <option value="">Earlier lists</option>
            <For each={l.earlier()}>
              {(item, i) => <option value={i()}>{item.title}</option>}
            </For>
          </select>
        </Show>
        <button
          type="button"
          aria-label="Previous location"
          onClick={() => l.step(-1)}
        >
          ↑
        </button>
        <button
          type="button"
          aria-label="Next location"
          onClick={() => l.step(1)}
        >
          ↓ <kbd>F8</kbd>
        </button>
        <button
          type="button"
          aria-label="Close locations"
          onClick={props.close}
        >
          ×
        </button>
      </div>
      <Show
        when={
          l.list()?.tour &&
          props.viewer() &&
          l.list()?.locations[l.index()]?.narration
        }
      >
        {(text) => (
          <div class="narration">
            <b>Stop {l.index() + 1}</b>
            <Markdown text={text()} />
          </div>
        )}
      </Show>
      <div
        class="results"
        ref={scroller}
        onScroll={() => setOffset(Math.floor(scroller.scrollTop / 28))}
      >
        <div style={{ height: `${rows().length * 28}px` }}>
          <For each={visible()}>
            {(hit, i) => {
              const index = () => first() + i();
              const range = hit.target.lines?.[0] ?? hit.target.base_lines?.[0];
              const group = () => hit.group ?? hit.target.path;
              const showGroup = () =>
                !i() ||
                group() !==
                  (rows()[index() - 1]?.group ??
                    rows()[index() - 1]?.target.path);
              return (
                <button
                  type="button"
                  title={[hit.target.path, hit.preview, hit.reason]
                    .filter(Boolean)
                    .join(" · ")}
                  disabled={hit.status === "unverified"}
                  classList={{
                    chosen: index() === l.index(),
                    agentPlace: !!hit.status,
                  }}
                  style={{ top: `${index() * 28}px` }}
                  onClick={() => l.select(index())}
                >
                  <span class="cut">
                    <bdi dir="ltr">{showGroup() ? group() : ""}</bdi>
                  </span>
                  <small>
                    {range
                      ? range[0] === range[1]
                        ? range[0]
                        : range.join("–")
                      : ""}
                  </small>
                  <Show
                    when={hit.status}
                    fallback={
                      <>
                        <code class="cut">{hit.preview}</code>
                        <span class="cut">{hit.reason}</span>
                      </>
                    }
                  >
                    <span class="cut">
                      <Markdown
                        text={hit.reason ?? hit.narration ?? ""}
                        events={hit.events}
                      />
                    </span>
                    <small>
                      {hit.target.base_lines ? "base · " : ""}
                      {hit.status}
                    </small>
                  </Show>
                </button>
              );
            }}
          </For>
        </div>
      </div>
    </section>
  );
}

type Mode = "file" | "all";
export function searchTools(
  snapshot: () => Comparison,
  path: () => string | undefined,
  viewer: () => Viewer | undefined,
  compared: () => boolean,
  locations: Locations,
  showSource: (location: Location) => void,
  fail: (e: unknown) => void,
) {
  // Following a hit can replace the view without changing the file.
  // Only a new path or snapshot should invalidate the same query.
  const filePath = createMemo(path);
  const [mode, setMode] = createSignal<Mode>();
  const [pinned, setPinned] = createSignal(false);
  const [refresh, setRefresh] = createSignal(0);
  const [text, setText] = createSignal("");
  const [directory, setDirectory] = createSignal("");
  const [changed, setChanged] = createSignal(false);
  const [sensitive, setSensitive] = createSignal(false);
  const [word, setWord] = createSignal(false);
  const [regex, setRegex] = createSignal(false);
  const [hits, setHits] = createSignal<Hit[]>([]);
  const [index, setIndex] = createSignal(-1);
  const [status, setStatus] = createSignal("");
  let field: HTMLInputElement | undefined;
  let version = 0;
  let results: LocationList | undefined;
  let pendingStep = 0;
  let pendingFile: { delta: number; jumped: number } | undefined;
  // A definition or use list may have displaced even a partially streamed
  // search. Keep the query in the bar and run it again on returning to it.
  function resume() {
    if (mode() === "all" && results && locations.list() !== results)
      setRefresh((n) => n + 1);
  }
  function start(next: Mode) {
    setPinned(false);
    setMode(next);
    queueMicrotask(() => {
      // A compact card can still be scrolled down to the directory controls.
      // Reveal the first row without scrolling the code behind it.
      field?.closest("search")?.scrollTo(0, 0);
      field?.focus({ preventScroll: true });
      field?.select();
    });
  }
  function close() {
    setMode();
    viewer()?.focus();
  }
  function dismiss() {
    const floating = locations.list()?.origin;
    locations.show();
    if (floating) viewer()?.focus();
    else if (mode() === "all") close();
  }
  function stepLocation(delta: number) {
    if (results && results === locations.list() && !results.locations.length)
      pendingStep = delta;
    else locations.step(delta);
  }
  async function step(delta: number) {
    setPinned(true);
    if (mode() === "all") {
      resume();
      if (results && results === locations.list()) stepLocation(delta);
      return;
    }
    const v = viewer(),
      n = hits().length;
    if (!n) {
      if (status() === "Searching…")
        pendingFile = { delta, jumped: locations.jumped() };
      return;
    }
    const i = ((index() < 0 && delta < 0 ? 0 : index()) + delta + n) % n;
    setIndex(i);
    const hit = hits()[i];
    // Leave rendered Markdown and changes-only views intact until the reader
    // actually follows a hit. A full source view can navigate in place.
    if (!v || v.rows.input.changes_only) {
      const span: Interval[] = [[hit.line, hit.line]];
      showSource({
        target: {
          path: hit.path,
          ...(hit.side === "base" ? { base_lines: span } : { lines: span }),
        },
        column: hit.start + 1,
        lastColumn: hit.end,
      });
      return;
    }
    // A newer jump can leave both the viewer and the Find cursor intact.
    const before = locations.jumped();
    const row = await v.rows.destination(hit.side, hit.line);
    if (locations.jumped() !== before) return;
    if (row === undefined || viewer() !== v || hits()[index()] !== hit) return;
    const keep = document.activeElement === field;
    v.jump(row, hit.side, hit.start + 1, hit.end);
    if (keep) field?.focus({ preventScroll: true });
  }
  createEffect(() => {
    const local = mode() === "file";
    viewer()?.matches(local ? hits() : [], local ? hits()[index()] : undefined);
  });
  createEffect(() => {
    const kind = mode(),
      value = text();
    version++;
    setHits([]);
    setIndex(-1);
    setStatus("");
    pendingStep = 0;
    pendingFile = undefined;
    results = undefined;
    if (!kind || !value) return;
    const local = kind === "file";
    if (!local) refresh();
    const at = snapshot();
    const input = {
      ...at,
      text: value,
      case_sensitive: sensitive(),
      word: word(),
      regex: regex(),
      path: local ? filePath() : undefined,
      directory: local ? "" : directory(),
      changed_only: !local && compared() && changed(),
    };
    if (local && !input.path) return;
    const stop = new AbortController();
    const id = version;
    setStatus("Searching…");
    // Replace the old hits immediately. Only the request waits for typing to pause.
    let list: LocationList = {
      title: `Search · ${value}`,
      snapshot: at,
      locations: [],
      status: "Searching…",
    };
    if (!local) {
      results = list;
      untrack(() => locations.show(list));
    }
    const timer = setTimeout(
      async () => {
        const found: Hit[] = [];
        const update = (next: LocationList) => {
          if (locations.list() !== list) return;
          list = next;
          results = next;
          locations.update(list);
          if (pendingStep && list.locations.length) {
            const delta = pendingStep;
            pendingStep = 0;
            locations.step(delta);
          }
        };
        try {
          const message = await search<Hit>(input, stop.signal, (batch) => {
            if (id !== version) return;
            if (local) {
              found.push(...batch);
              return;
            }
            const entries = batch.map((hit) => ({
              target: {
                path: hit.path,
                lines: [[hit.line, hit.line] as Interval],
              },
              column: hit.start + 1,
              lastColumn: hit.end,
              preview: hit.preview,
            }));
            update({ ...list, locations: list.locations.concat(entries) });
          });
          if (id !== version) return;
          if (local) {
            setHits(found);
            // Enter may arrive in the same keystroke sequence as the query.
            // A later edit, close or code jump cancels this first step.
            const queued = pendingFile;
            pendingFile = undefined;
            if (found.length && queued?.jumped === locations.jumped())
              step(queued.delta).catch(fail);
          } else
            update({
              ...list,
              status: message || (!list.locations.length ? "No matches" : ""),
            });
          setStatus(local ? message : "");
        } catch (e) {
          if (!stop.signal.aborted) {
            setStatus(String(e));
            if (!local) update({ ...list, status: "Search stopped" });
          }
        }
      },
      local ? 0 : 25,
    );
    onCleanup(() => {
      clearTimeout(timer);
      stop.abort();
      if (local || list !== locations.list()) return;
      if (!text()) locations.show();
      else if (list.status === "Searching…")
        locations.update(
          list.locations.length
            ? { ...list, status: "Search stopped" }
            : undefined,
        );
    });
  });
  function key(e: KeyboardEvent) {
    if (
      mode() &&
      !e.altKey &&
      (e.ctrlKey || e.metaKey) &&
      e.key.toLowerCase() === "f" &&
      (e.shiftKey || path())
    ) {
      e.preventDefault();
      start(e.shiftKey ? "all" : "file");
      return true;
    }
    if (e.key === "F8" && locations.list()) {
      pin();
      e.preventDefault();
      stepLocation(e.shiftKey ? -1 : 1);
      return true;
    }
    if (
      e.key === "Escape" &&
      mode() &&
      (!locations.list()?.origin || e.target === field)
    ) {
      e.preventDefault();
      close();
      return true;
    }
    if (
      e.key === "Enter" &&
      mode() &&
      (e.target === field ||
        (mode() === "file" &&
          e.target instanceof HTMLElement &&
          e.target.closest(".code")))
    ) {
      e.preventDefault();
      step(e.shiftKey ? -1 : 1).catch(fail);
      return true;
    }
    return false;
  }
  const commands = (): Command[] => [
    {
      name: "Close locations",
      key: "Escape",
      enabled: !!locations.list()?.origin,
      run: dismiss,
    },
    {
      name: "Search in the file",
      key: "Ctrl-f",
      enabled: !!path(),
      run: () => start("file"),
    },
    {
      name: "Search in all files",
      key: "Ctrl-Shift-f",
      run: () => start("all"),
    },
    {
      name: "Next location",
      key: "F8",
      enabled: !!locations.list(),
      run: () => locations.step(1),
    },
    {
      name: "Previous location",
      key: "Shift-F8",
      enabled: !!locations.list(),
      run: () => locations.step(-1),
    },
    {
      name: "Recall last location list",
      enabled: !!locations.earlier().length,
      run: () => {
        close();
        locations.show(locations.earlier()[0]);
      },
    },
  ];
  const Bar = () => (
    <Show when={mode()}>
      <search class="findBar" classList={{ pinned: pinned() }}>
        <Show when={pinned()}>
          <button
            type="button"
            aria-label="Search options"
            title="Search options"
            onClick={() => start(mode() ?? "file")}
          >
            {mode() === "file" ? "File" : "All files"} ▾
          </button>
        </Show>
        <div class="findTools findOptions">
          <button
            type="button"
            aria-pressed={mode() === "file"}
            disabled={!path()}
            onClick={() => start("file")}
          >
            File
          </button>
          <button
            type="button"
            aria-pressed={mode() === "all"}
            onClick={() => start("all")}
          >
            All files
          </button>
        </div>
        <input
          ref={field}
          aria-label={
            mode() === "file" ? "Search in the file" : "Search in all files"
          }
          placeholder="Find…"
          value={text()}
          onFocus={resume}
          onInput={(e) => setText(e.currentTarget.value)}
        />
        <div class="findTools findOptions">
          <button
            type="button"
            aria-label="Match case"
            title="Match case"
            aria-pressed={sensitive()}
            onClick={() => setSensitive(!sensitive())}
          >
            Aa
          </button>
          <button
            type="button"
            aria-label="Whole word"
            title="Whole word"
            aria-pressed={word()}
            onClick={() => setWord(!word())}
          >
            ab
          </button>
          <button
            type="button"
            aria-label="Regular expression"
            title="Regular expression"
            aria-pressed={regex()}
            onClick={() => setRegex(!regex())}
          >
            .*
          </button>
        </div>
        <Show
          when={mode() === "all"}
          fallback={
            <div class="findTools">
              <span class="findCount">
                {index() + 1} / {hits().length}
              </span>
              <button
                type="button"
                aria-label="Previous match"
                onClick={() => step(-1).catch(fail)}
              >
                ↑
              </button>
              <button
                type="button"
                aria-label="Next match"
                onClick={() => step(1).catch(fail)}
              >
                ↓
              </button>
            </div>
          }
        >
          <div class="searchScope">
            <input
              aria-label="Directory"
              placeholder="Directory"
              value={directory()}
              onInput={(e) => setDirectory(e.currentTarget.value)}
            />
            <Show when={compared()}>
              <label>
                <input
                  type="checkbox"
                  checked={changed()}
                  onChange={(e) => setChanged(e.currentTarget.checked)}
                />{" "}
                Changed files
              </label>
            </Show>
          </div>
        </Show>
        <button
          class="findClose"
          type="button"
          aria-label="Close search"
          onClick={close}
        >
          ×
        </button>
        <Show when={status() && status() !== "Searching…"}>
          <small class="cut" title={status()}>
            {status()}
          </small>
        </Show>
      </search>
    </Show>
  );
  const Panel = () => (
    <Show when={locations.list()}>
      <LocationPanel locations={locations} viewer={viewer} close={dismiss} />
    </Show>
  );
  function pin() {
    if (mode()) setPinned(true);
  }
  return { commands, start, Bar, Panel, key, pin, stop: () => setMode() };
}
