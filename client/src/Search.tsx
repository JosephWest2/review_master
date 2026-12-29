import {
  batch,
  createEffect,
  createMemo,
  createRenderEffect,
  createSignal,
  For,
  on,
  onCleanup,
  onMount,
  Show,
  untrack,
} from "solid-js";
import { insert } from "solid-js/web";
import { basename, type Comparison, type Interval, type Side } from "./api";
import { starting } from "./behaviour";
import { type Command, choice, closes, is } from "./commands";
import { DefinitionResults } from "./DefinitionResults";
import type { followCode } from "./Follow";
import {
  type Lists,
  type Location,
  type LocationList,
  type Locations,
  sameSnapshot,
  sameSource,
} from "./locations";
import {
  drawnRows,
  focusList,
  rowsInView,
  resultRow as size,
  steadyRows,
} from "./look";
import { Markdown } from "./Markdown";
import type { Place } from "./navigation";
import { Keys } from "./Overlay";
import { type Hit, search } from "./searchStream";
import { emphasized, UsageResults } from "./UsageResults";
import { choicesTitle } from "./viewer/candidate";
import { shorten } from "./viewer/documentation";
import type { Rows } from "./viewer/rows";
import { wordAt } from "./viewer/selection";
import { ordered, type Point, type Viewer } from "./viewer/target";
import { placeNavigation } from "./viewer/usage";

interface PanelProps {
  locations: Locations;
  viewer: () => Viewer | undefined;
  close: () => void;
}

function LocationHeader(props: Pick<PanelProps, "locations" | "close">) {
  const l = props.locations;
  return (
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
            plain
            text={l.list()?.title ?? ""}
            events={l.list()?.titleEvents}
          />
        </strong>
        <span class="cut">{l.list()?.by}</span>
      </Show>
      <span class="locationCount">
        {l.index() >= 0 ? `${l.index() + 1} / ` : ""}
        {l.list()?.locations.length}
        {l.list()?.more ? "+" : ""}
      </span>
      <Show when={l.list()?.badge}>
        {(badge) => <span class="provenance">{badge()}</span>}
      </Show>
      <Show when={l.list()?.status}>
        <small>{l.list()?.status}</small>
      </Show>
      <Show when={l.list()?.more}>
        {(more) => (
          <button
            type="button"
            class="link"
            onClick={(e) => {
              // This button goes. The keyboard goes on in the list.
              const list = e.currentTarget
                .closest(".locations")
                ?.querySelector<HTMLElement>(".results");
              more()();
              if (list) focusList(list);
            }}
          >
            More uses
          </button>
        )}
      </Show>
      <Show when={l.list()?.search}>
        {(search) => (
          <button type="button" class="link" onClick={() => search().run()}>
            {/* A search reads the new side only. */}
            Search {search().side === "base" ? "the new side" : "all files"} for{" "}
            {l.list()?.usage}
          </button>
        )}
      </Show>
      <div class="spacer" />
      <LocationControls {...props} />
    </div>
  );
}

function LocationControls(props: Pick<PanelProps, "locations" | "close">) {
  const l = props.locations;
  return (
    <>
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
        ↓ <Keys id="next_location" first />
      </button>
      <button type="button" aria-label="Close locations" onClick={props.close}>
        ×
      </button>
    </>
  );
}

// A hover card for a resolved name is its declaration. Choices are not.
function declarationOf(card?: HTMLElement) {
  if (card?.dataset.declaration === undefined) return;
  const copy = document.createElement("div");
  copy.className = "symbolCard";
  copy.append(...card.childNodes);
  shorten(copy);
  return copy;
}

function NavigationPanel(
  props: PanelProps & Pick<ReturnType<typeof followCode>, "anchor">,
) {
  const { locations: l, viewer } = props;
  // A preview lives outside the virtualized source. Hand the same node
  // to the result list so it survives jumping to another file, and keep
  // its declaration above the uses of that name.
  const taken = l.takePreview();
  let pinned = taken?.box;
  const preview = taken?.element;
  const panel = preview ?? document.createElement("div");
  l.panel = panel;
  const [declaration, setDeclaration] = createSignal(declarationOf(preview));
  panel.replaceChildren();
  panel.removeAttribute("style");
  panel.className = "locations navigationResults";
  if (!preview) {
    // Once. The list moves between parents, and would fade in at each of them.
    panel.classList.add("arriving");
    panel.addEventListener("animationend", () =>
      panel.classList.remove("arriving"),
    );
  }
  panel.dataset.area = "pop-up";
  panel.role = "region";
  panel.setAttribute("aria-label", "Location list");
  const uses = () => l.list()?.usage !== undefined;
  createRenderEffect(() => {
    panel.classList.toggle("usagePanel", uses());
    panel.classList.toggle("definitionPanel", !uses());
    panel.classList.toggle("candidateCard", !uses());
  });
  const controls = { locations: l, close: props.close };
  insert(
    panel,
    <Show
      when={uses()}
      fallback={
        <>
          <div class="candidateHeading">
            <code class="cut" title={l.list()?.title}>
              {l.list()?.definition}
            </code>
            <span
              class="provenance"
              title={
                l.list()?.badge &&
                "Only the name leads here. The code it is from can be missing, such as a submodule that is not checked out."
              }
            >
              {l.list()?.heading ??
                choicesTitle(
                  l.list()?.badge ? "Possible" : "Multiple",
                  l.list()?.locations.length ?? 0,
                )}
            </span>
          </div>
          <DefinitionResults locations={l} />
          <div class="candidateFoot locationHeader">
            <span class="locationCount cut">
              {l.index() >= 0 ? `${l.index() + 1} / ` : ""}
              {l.list()?.locations.length}
              {l.index() < 0 &&
                (l.list()?.locations.length === 1 ? " match" : " matches")}
            </span>
            <Show when={l.list()?.status}>
              <small>{l.list()?.status}</small>
            </Show>
            <LocationControls {...controls} />
          </div>
        </>
      }
    >
      <Show when={declaration()}>
        {(card) => <div class="usageDeclaration">{card()}</div>}
      </Show>
      <LocationHeader {...controls} />
      <UsageResults locations={l} />
    </Show>,
  );
  const origin = createMemo(() => l.list()?.origin);
  const anchor = createMemo(() => props.anchor(l.list()));
  let first = true;
  let last: LocationList["source"];
  createEffect(
    on([origin, anchor], ([, here]) => {
      const source = l.list()?.source;
      // Another list for the same name opens where this one is.
      const same = sameSource(source, last);
      if (same && panel.dataset.arrow === "left")
        pinned ??= panel.getBoundingClientRect();
      last = source;
      // A list for another name brings that name's card, if any.
      if (!first) {
        const card = l.takePreview()?.element;
        if (card || !same) setDeclaration(declarationOf(card));
        if (card !== panel) card?.remove();
      }
      first = false;
      const position = placeNavigation(
        panel,
        viewer,
        source,
        !!here,
        l.pinned,
        pinned,
      );
      pinned = undefined;
      if (!position) return;
      createEffect(
        on([props.viewer, l.landed], ([v, id], previous) => {
          if (previous) position.moved(v !== previous[0], id !== previous[1]);
        }),
      );
      createEffect(on(l.list, () => position.open(), { defer: true }));
      onCleanup(position.destroy);
    }),
  );
  // The list moves between the code and the area over it.
  onCleanup(() => panel.remove());
  return null;
}

// The search field names the row that it chose by this.
const rowId = (index: number) => `location-${index}`;

function found({ preview = "", match }: Location) {
  if (!match || match[0] === match[1]) return preview;
  const chars = [...preview];
  const part = (from: number, to?: number) => chars.slice(from, to).join("");
  return emphasized(
    part(0, match[0]).trimStart(),
    part(...match),
    part(match[1]),
  );
}

function LocationPanel(props: PanelProps) {
  const { locations: l } = props;
  let panel!: HTMLElement;
  let scroller!: HTMLDivElement;
  const source = createMemo(() => l.list()?.snapshot);
  // Pick the other half of the code area on opening and after a jump.
  // Paging or moving the pointer over the list must not move its controls.
  function place(opening: boolean) {
    if (!panel.isConnected) return;
    const viewer = props.viewer();
    const target = viewer?.target();
    const area = panel.parentElement?.getBoundingClientRect();
    const line = viewer && target && viewer.rect(target.row);
    const above = line && area ? line.top - area.top : 0;
    const below = line && area ? area.bottom - line.bottom : 0;
    panel.classList.toggle("above", above > below);
    // Leave the whole line clear even when a short window or zoom
    // makes the normal panel taller than half the reading area.
    if (line && area)
      panel.style.setProperty("--room", `${Math.max(above, below)}px`);
    else panel.style.removeProperty("--room");
    if (opening || l.index() >= 0) reveal(l.index());
  }
  // The banner resizes the code before a same-file jump. Measure once
  // the jump has painted its target and the list has its final height.
  createEffect(
    on([props.viewer, source, l.landed], ([, origin], previous) => {
      const opening = !previous || previous[1] !== origin;
      queueMicrotask(() => place(opening));
    }),
  );
  const [offset, setOffset] = createSignal(0);
  const { scroll, place: putAt } = rowsInView(
    () => scroller,
    size,
    setOffset,
    l.index,
    () => reveal(l.index()),
  );
  const first = () => Math.max(0, offset() - 4);
  const rows = () => l.list()?.locations ?? [];
  const { drawn, onFocus } = drawnRows(
    () => scroller,
    first,
    () => first() + 48,
    () => rows().length,
    rows,
  );
  const visible = createMemo(() => drawn().map((row) => rows()[row]));
  function reveal(index: number) {
    if (!scroller) return;
    if (index < 0) {
      // An empty list has no height, and does not tell that it scrolled.
      putAt(0);
      return;
    }
    const top = index * size();
    const height = scroller.clientHeight;
    if (top < scroller.scrollTop || top + size() > scroller.scrollTop + height)
      scroller.scrollTop = top - (height - size()) / 2;
    // With a tall header and only one row of space, the outer panel can
    // also scroll. Keep the choice visible without scrolling the reader.
    if (panel.scrollHeight > panel.clientHeight) {
      const box = panel.getBoundingClientRect();
      const y = scroller.getBoundingClientRect().top + top - scroller.scrollTop;
      if (y + size() > box.bottom)
        panel.scrollTop += Math.ceil(y + size() - box.bottom);
      else if (y < box.top) panel.scrollTop -= Math.ceil(box.top - y);
    }
  }
  createEffect(on(l.cursor, () => reveal(l.index())));
  return (
    <section
      ref={panel}
      class="locations"
      data-area="pop-up"
      aria-label="Location list"
    >
      <LocationHeader locations={l} close={props.close} />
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
        {...(l.list()?.searched && {
          id: "search-results",
          role: "listbox",
          "aria-label": l.list()?.title,
        })}
        ref={scroller}
        style={{ "--row-height": `${size()}px` }}
        onScroll={scroll}
      >
        <div
          style={{ height: `${rows().length * size()}px` }}
          ref={(list) =>
            steadyRows(list, visible, (hit, i) => {
              const index = () => drawn()[i()];
              const range = hit.target.lines?.[0] ?? hit.target.base_lines?.[0];
              const group = () => hit.group ?? hit.target.path;
              const showGroup = () =>
                !i() ||
                group() !==
                  (rows()[index() - 1]?.group ??
                    rows()[index() - 1]?.target.path);
              const option = () =>
                l.list()?.searched && {
                  role: "option" as const,
                  id: rowId(index()),
                  "aria-selected": index() === l.index(),
                  "aria-posinset": index() + 1,
                  "aria-setsize": rows().length,
                  "aria-label": `${hit.target.path} line ${range?.[0]} · ${hit.preview?.trim()}`,
                };
              return (
                <button
                  type="button"
                  {...option()}
                  title={[hit.target.path, hit.preview, hit.reason, hit.problem]
                    .filter(Boolean)
                    .join(" · ")}
                  data-index={index()}
                  disabled={hit.status === "unverified"}
                  classList={{
                    chosen: index() === l.index(),
                    agentPlace: !!hit.status,
                  }}
                  style={{ top: `${index() * size()}px` }}
                  onFocus={() => onFocus(index())}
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
                        <code class="cut">{found(hit)}</code>
                        <span class="cut">{hit.reason}</span>
                      </>
                    }
                  >
                    <span class="placeText">
                      <span class="cut">
                        <Markdown
                          plain
                          text={hit.reason ?? hit.narration ?? ""}
                          events={hit.events}
                        />
                      </span>
                      <small>
                        {[hit.target.base_lines && "base", hit.problem]
                          .filter(Boolean)
                          .join(" · ")}
                      </small>
                    </span>
                  </Show>
                </button>
              );
            })
          }
        />
      </div>
    </section>
  );
}

// Whether a match is on this row or after it. The row of the match itself is
// often not loaded.
function follows(rows: Rows, at: Point, { side, line, before }: Hit) {
  const { head, base, changed, head_anchor = 1 } = rows.data.get(at.row) ?? {};
  // Split has the old and the new version on one row. All old lines of a change
  // come before its new ones.
  const old = base && (!head || (changed && at.side === "base"));
  if (side === "base")
    return old ? line >= base.line : (before ?? 0) > (head?.line ?? 0);
  let first = head?.line ?? head_anchor;
  if (old)
    for (let row = at.row - 1; rows.data.get(row)?.changed; row--)
      first = rows.data.get(row)?.head?.line ?? first;
  return line >= first;
}

type Mode = "file" | "all";
export function searchTools(
  snapshot: () => Comparison,
  newest: () => Comparison,
  path: () => string | undefined,
  viewer: () => Viewer | undefined,
  compared: () => boolean,
  newOnly: () => boolean,
  locations: Lists,
  {
    anchor,
    viewerOf,
  }: Pick<ReturnType<typeof followCode>, "anchor" | "viewerOf">,
  // The code that a key is for, which can be in the second pane.
  aimed: () => Viewer | undefined,
  // Shows the source, and returns the way back if it was a rendered document.
  // Ask for that while the bar is open, because closing it moves the code.
  source: () => (() => (() => void) | undefined) | undefined,
  fail: (e: unknown) => void,
) {
  const [mode, setMode] = createSignal<Mode>();
  const [refresh, setRefresh] = createSignal(0);
  const [text, setText] = createSignal("");
  const [directory, setDirectory] = createSignal("");
  const [changed, setChanged] = starting("search.changed_only");
  const [sensitive, setSensitive] = starting("search.match_case");
  const [word, setWord] = starting("search.whole_word");
  // The query is a name `f` picked up, not text typed or selected.
  const [named, setNamed] = createSignal(false);
  const [regex, setRegex] = starting("search.regex");
  const [found, setFound] = createSignal<Hit[]>([]);
  // New only finds old text just in the removed lines that are open.
  const hits = createMemo(() => {
    if (!compared() || !newOnly()) return found();
    const removed = viewer()?.rows.page?.removed ?? [];
    return found().filter(
      ({ side, line }) =>
        side === "head" ||
        removed.some(([first, last]) => first <= line && line <= last),
    );
  });
  // Opening or folding lines keeps the current match.
  const [match, setMatch] = createSignal<Hit>();
  const index = createMemo(() => hits().indexOf(match() as Hit));
  // Another place is on screen. Find goes on from there.
  let moved = false;
  // The match that the reader was at in that place, if any.
  let seen: Place["match"];
  // The match that was opened from a search in all files, while the reader is there.
  const [opened, setOpened] = createSignal<Place["match"]>();
  const leave = () => setOpened();
  function arrive(at?: Place["match"]) {
    moved = true;
    rendered = undefined;
    seen = at;
    setMatch();
    setOpened(at?.end === undefined ? undefined : at);
  }
  // That match, unless the reader has gone elsewhere since. Scrolling it out of
  // view leaves it the target, but the reader is at another row.
  function still(v: Viewer, row: number) {
    const at = v.target();
    if (
      at?.row !== row ||
      at?.side !== seen?.side ||
      at?.cell.line !== seen?.line ||
      at?.column !== seen?.column
    )
      return -1;
    return hits().findIndex(
      ({ side, line, start }) =>
        side === seen?.side && line === seen.line && start + 1 === seen.column,
    );
  }
  const [status, setStatus] = createSignal("");
  let field: HTMLInputElement | undefined;
  let version = 0;
  let results: LocationList | undefined;
  let pendingStep = 0;
  // Presses of the arrow keys that came before the first results.
  let pendingChoice = 0;
  // The file that was open when this text was first searched for. A search that
  // runs again keeps its order.
  let near: { text: string; path?: string } | undefined;
  // The occurrence `f` was pressed on becomes the current match.
  let current: Place["match"];
  function place(): Place["match"] {
    const hit = match();
    if (!hit) return opened();
    return { side: hit.side, line: hit.line, column: hit.start + 1 };
  }
  function pick() {
    const at = current;
    current = undefined;
    if (!at) return;
    const i = hits().findIndex(
      (hit) =>
        hit.side === at.side &&
        hit.line === at.line &&
        hit.start < at.column &&
        at.column <= hit.end,
    );
    if (i >= 0) setMatch(hits()[i]);
  }
  // The query and the options from before `f`, which has its own. They come back
  // for the next search, with the options that the person changed meanwhile.
  let before:
    | { text: string; sensitive: boolean; word: boolean; regex: boolean }
    | undefined;
  function restore(query?: string) {
    const saved = before;
    before = undefined;
    batch(() => {
      if (saved) {
        setSensitive(saved.sensitive);
        setWord(saved.word);
        setRegex(saved.regex);
      }
      setNamed(false);
      setText(query ?? saved?.text ?? text());
    });
  }
  const options = {
    sensitive: [sensitive, setSensitive],
    word: [word, setWord],
    regex: [regex, setRegex],
  } as const;
  function toggle(option: keyof typeof options) {
    const [get, set] = options[option];
    const on = !get();
    if (before) before[option] = on;
    set(on);
  }
  // How to go back to the document that Find opened on. A jump leaves it.
  let rendered:
    | { back: () => (() => void) | undefined; jumps: number }
    | undefined;
  function stop() {
    rendered = undefined;
    batch(() => {
      setMode();
      restore();
    });
  }
  // Like `*` in Vim: the name under the pointer, a focused name or a
  // one-line selection, as a whole word with its case.
  function findName() {
    // A button of the bar has the focus, and nothing else is pointed at.
    if (
      document.activeElement?.closest(".findBar") &&
      !document.querySelector(":is(.code, .navigationResults):hover")
    )
      return;
    // The name can be in the second pane. The bar searches the main one.
    const v = aimed();
    const aim = v?.commandTarget();
    const pin = aim?.clicked ? undefined : locations.command()?.list();
    let name = pin?.usage ?? pin?.definition;
    let at: typeof current;
    let picked = !!name;
    const target = name ? undefined : v?.target();
    if (target) {
      const { cell, selection } = target;
      // Search reports an unchanged line once, on the head side.
      const row = viewer()?.rows.at(target.side, cell.line);
      const [side, line]: [string, number] =
        target.side === "base" && row?.head && !row.changed
          ? ["head", row.head.line]
          : [target.side, cell.line];
      const [first, last] = selection ? ordered(selection) : [];
      if (
        selection &&
        !selection.whole &&
        first &&
        last &&
        first.row === last.row &&
        first.side === last.side &&
        first.column < last.column
      ) {
        name = [...cell.text].slice(first.column - 1, last.column - 1).join("");
        at = { side, line, column: first.column };
        picked = false;
      } else {
        const chars = [...cell.text];
        const found = wordAt(
          cell.text,
          chars.slice(0, target.column - 1).join("").length,
          false,
          v?.rows.page?.[target.side].language,
        );
        // Only the index can tell the `#` of a private name from one in text.
        const span = v?.rows.links.occurrence(target)?.columns;
        const link = span && chars.slice(span[0] - 1, span[1]).join("");
        name = found && link === `#${found.word}` ? link : found?.word;
        picked = !!found;
        at = found ? { side, line, column: target.column } : undefined;
      }
    }
    if (!name || !path()) return;
    // A match is current only in the file that the bar searches.
    const page = viewer()?.rows.page;
    const open = target?.side === "base" ? page?.previous : undefined;
    current = !target || target.path === (open ?? path()) ? at : undefined;
    const same =
      mode() === "file" &&
      text() === name &&
      sensitive() &&
      word() &&
      !regex() &&
      named() === picked;
    if (same) return pick();
    take("file", name, picked);
  }
  // Looks for a name with its case, as a whole word.
  function take(kind: Mode, name: string, picked: boolean) {
    before ??= {
      text: text(),
      sensitive: sensitive(),
      word: word(),
      regex: regex(),
    };
    batch(() => {
      setMode(kind);
      setSensitive(true);
      setWord(true);
      setNamed(picked);
      setRegex(false);
      setText(name);
    });
  }
  function all(name: string) {
    batch(() => {
      setDirectory("");
      setChanged(false);
      take("all", name, true);
      start("all");
    });
  }
  // A definition or use list may have displaced even a partially streamed
  // search. Keep the query in the bar and run it again on returning to it.
  function resume() {
    if (mode() === "all" && results && locations.list() !== results)
      setRefresh((n) => n + 1);
  }
  // The results in view renew themselves when the page goes on. They never take
  // the place of a list that was opened after them.
  createEffect(
    on(
      snapshot,
      (at) => {
        if (results !== locations.list()) return;
        if (results && !sameSnapshot(results.snapshot, at))
          setRefresh((n) => n + 1);
      },
      { defer: true },
    ),
  );
  function start(next: Mode) {
    if (next === "file") {
      const back = source();
      if (back) rendered = { back, jumps: locations.jumped() };
    } else if (results && !sameSnapshot(results.snapshot, newest()))
      setRefresh((n) => n + 1);
    setMode(next);
    queueMicrotask(() => {
      field?.focus();
      field?.select();
    });
  }
  function close() {
    const back =
      rendered?.jumps === locations.jumped() ? rendered.back() : undefined;
    stop();
    viewer()?.focus();
    back?.();
  }
  function dismissPin(pin: Locations) {
    const from = viewerOf(pin.list()?.source);
    locations.close(pin);
    from?.focus();
  }
  function dismiss() {
    const floating = locations.list()?.origin;
    if (floating) return dismissPin(locations.active());
    locations.show();
    if (mode() === "all") close();
    else viewer()?.focus();
  }
  function stepLocation(delta: number) {
    if (results && results === locations.list() && !results.locations.length)
      pendingStep = delta;
    else locations.step(delta);
  }
  // The arrow keys choose a result, and Enter opens it.
  function choose(delta: number) {
    resume();
    if (!results || results !== locations.list()) return;
    if (results.locations.length) locations.choose(delta);
    else pendingChoice = Math.max(0, pendingChoice + delta);
  }
  function go(delta: number) {
    if (delta > 0 && locations.chosen()) locations.select(locations.cursor());
    else locations.step(delta);
  }
  async function step(delta: number) {
    if (mode() === "all") {
      resume();
      if (!results || results !== locations.list()) return;
      if (results.locations.length) go(delta);
      else pendingStep = delta;
      return;
    }
    const v = viewer();
    if (!v || searching()) {
      pendingStep += delta;
      return;
    }
    const n = hits().length;
    if (!n) return;
    let from = index() < 0 && delta < 0 ? 0 : index();
    const start = v.referenceSelection().selection?.anchor;
    if (moved && !match() && start) {
      const next = hits().findIndex((hit) => follows(v.rows, start, hit));
      from = still(v, start.row);
      if (from < 0) from = (next < 0 ? n : next) - (delta > 0 ? 1 : 0);
    }
    const hit = hits()[(((from + delta) % n) + n) % n];
    const last = match();
    setMatch(hit);
    // A newer jump can leave both the viewer and the Find cursor intact.
    const before = locations.jumped();
    const row = await v.rows.destination(hit.side, hit.line);
    if (locations.jumped() !== before) return;
    if (hits()[index()] !== hit) return;
    if (viewer() !== v) {
      // Another layout took the place of the code meanwhile.
      setMatch(last);
      return step(delta);
    }
    const keep = document.activeElement === field;
    locations.seek();
    leave();
    if (row !== undefined) v.jump(row, hit.side, hit.start + 1, hit.end);
    else
      await v.open({
        side: hit.side,
        line: hit.line,
        column: hit.start + 1,
        lastColumn: hit.end,
      });
    if (keep) field?.focus();
  }
  // A step waits for the matches, and for the code while another layout loads.
  const searching = () => status() === "Searching…";
  createEffect(() => {
    if (mode() !== "file" || !viewer() || searching()) return;
    const delta = pendingStep;
    pendingStep = 0;
    if (delta) untrack(() => step(delta)).catch(fail);
  });
  createEffect(() => {
    const v = viewer();
    if (mode() === "file") return v?.matches(hits(), hits()[index()]);
    const at = opened();
    const file = path();
    // The viewer can still have the file before.
    if (!at || !file || v?.rows.page?.path !== file) return v?.matches([]);
    const { line, column, end = column } = at;
    const hit: Hit = {
      path: file,
      side: at.side as Side,
      line,
      start: column - 1,
      end,
    };
    v.matches([hit], hit);
  });
  createEffect(() => {
    const kind = mode(),
      value = text();
    version++;
    setFound([]);
    setMatch();
    setStatus("");
    pendingStep = 0;
    pendingChoice = 0;
    results = undefined;
    if (kind !== "all" || near?.text !== value) near = undefined;
    if (!kind || !value) return;
    const local = kind === "file";
    if (!local) {
      refresh();
      near ??= { text: value, path: untrack(path) };
    }
    // A newer version alone does not start this again.
    const at = local ? snapshot() : untrack(newest);
    const input = {
      ...at,
      text: value,
      case_sensitive: sensitive(),
      word: word(),
      name: named(),
      regex: regex(),
      path: local ? path() : undefined,
      directory: local ? "" : directory(),
      near: near?.path,
      changed_only: !local && compared() && changed(),
    };
    if (local && !input.path) return;
    const stop = new AbortController();
    const id = version;
    setStatus("Searching…");
    // Replace the old hits immediately. Only the request waits for typing to pause.
    let list: LocationList = {
      title: `Search · ${value}`,
      searched: !local,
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
          if (!list.locations.length) return;
          if (pendingChoice) locations.choose(pendingChoice);
          pendingChoice = 0;
          const delta = pendingStep;
          pendingStep = 0;
          if (delta) go(delta);
        };
        try {
          const message = await search<Hit>(
            input,
            stop.signal,
            (batch, percent) => {
              if (id !== version) return;
              if (local) {
                found.push(...batch);
                return;
              }
              const entries = batch.map(({ offset = 0, ...hit }) => ({
                target: {
                  path: hit.path,
                  lines: [[hit.line, hit.line] as Interval],
                },
                column: hit.start + 1,
                lastColumn: hit.end,
                preview: hit.preview,
                match: [offset, offset + hit.end - hit.start] as Interval,
              }));
              update({
                ...list,
                locations: list.locations.concat(entries),
                status: `Searching… ${percent}%`,
              });
            },
          );
          if (id !== version) return;
          if (local) {
            setFound(found);
            pick();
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
      // The text was cleared. Closing the bar can empty it too, after `f`.
      if (mode() && !text()) locations.show();
      else if (list.status?.startsWith("Searching…"))
        locations.update(
          list.locations.length
            ? { ...list, status: "Search stopped" }
            : undefined,
        );
    });
  });
  function key(e: KeyboardEvent) {
    const up = is(e, "pointed_up");
    if (
      (up || is(e, "pointed_down")) &&
      locations.command() &&
      !document.activeElement?.matches("input,select,textarea")
    ) {
      e.preventDefault();
      locations.step(up ? -1 : 1);
      return true;
    }
    if (closes(e) && e.target !== field) {
      const pin = locations.pointed();
      if (pin) {
        e.preventDefault();
        dismissPin(pin);
        return true;
      }
    }
    const location = choice(e, "next_location", "previous_location");
    if (location && locations.list()) {
      e.preventDefault();
      stepLocation(location === "next_location" ? 1 : -1);
      return true;
    }
    if (
      closes(e) &&
      mode() &&
      (!locations.list()?.origin || e.target === field)
    ) {
      e.preventDefault();
      close();
      return true;
    }
    const move = choice(e, "choose_previous", "choose_next");
    if (move && mode() === "all" && e.target === field) {
      e.preventDefault();
      choose(move === "choose_next" ? 1 : -1);
      return true;
    }
    const match = choice(e, "next_match", "previous_match");
    if (
      match &&
      mode() &&
      (e.target === field ||
        (mode() === "file" &&
          e.target instanceof HTMLElement &&
          e.target.matches(".code")))
    ) {
      e.preventDefault();
      step(match === "next_match" ? 1 : -1).catch(fail);
      return true;
    }
    return false;
  }
  const commands = (): Command[] => [
    {
      id: "close",
      name: "Close locations",
      enabled: !!locations.list(),
      run: dismiss,
    },
    {
      id: "find",
      enabled: !!path(),
      run: () => start("file"),
    },
    {
      id: "find_name",
      enabled: !!path(),
      run: findName,
    },
    {
      id: "find_all",
      run: () => start("all"),
    },
    {
      id: "next_location",
      enabled: !!locations.list(),
      run: () => locations.step(1),
    },
    {
      id: "previous_location",
      enabled: !!locations.list(),
      run: () => locations.step(-1),
    },
    {
      id: "recall_list",
      enabled: !!locations.earlier().length,
      run: () => {
        close();
        locations.show(locations.earlier()[0]);
      },
    },
    {
      id: "next_match",
      enabled: !!mode(),
      run: () => step(1).catch(fail),
    },
    {
      id: "previous_match",
      enabled: !!mode(),
      run: () => step(-1).catch(fail),
    },
  ];
  // The bar takes its height from the top of the code. Scroll by the same
  // amount, with room at the end of a short file, so the text stays put.
  function steady(bar: HTMLElement) {
    const code = bar.parentElement?.querySelector<HTMLElement>(
      ".readingSurface > .canvas > .code",
    );
    if (!code) return;
    const shown = () => code.querySelector<HTMLElement>(".block");
    const block = shown();
    const height = bar.offsetHeight;
    if (block) {
      const top = code.scrollTop + height;
      block.style.minHeight = `calc(100% + ${top}px)`;
      code.scrollTop = top;
    }
    onCleanup(() => {
      // Read before the bar goes, when the end of the file can move the code.
      const top = code.scrollTop - height;
      const open = shown();
      queueMicrotask(() => {
        // Another file that opens with this has a place of its own.
        if (!open?.isConnected) return;
        open.style.minHeight = "";
        code.scrollTop = top;
      });
    });
  }
  // Only once the search has ended, and why when it could not.
  const counted = () => {
    if (!text() || status() === "Searching…") return "";
    if (status() && !hits().length) return status();
    return `${index() + 1} of ${hits().length}`;
  };
  const Bar = () => (
    <Show when={mode()}>
      <div
        class="findBar bar"
        data-area="find-bar"
        ref={(bar) => onMount(() => steady(bar))}
      >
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
        <input
          ref={field}
          aria-label={
            mode() === "file" ? "Search in the file" : "Search in all files"
          }
          {...(mode() === "all" && {
            role: "combobox",
            "aria-autocomplete": "list",
            "aria-controls": "search-results",
            "aria-expanded": !!(
              locations.list()?.searched && locations.list()?.locations.length
            ),
            "aria-activedescendant": locations.chosen()
              ? rowId(locations.cursor())
              : undefined,
          })}
          placeholder="Find…"
          value={text()}
          onFocus={resume}
          onInput={(e) => {
            moved = false;
            restore(e.currentTarget.value);
          }}
        />
        <button
          type="button"
          aria-label="Match case"
          title="Match case"
          aria-pressed={sensitive()}
          onClick={() => toggle("sensitive")}
        >
          Aa
        </button>
        <button
          type="button"
          aria-label="Whole word"
          title="Whole word"
          aria-pressed={word()}
          onClick={() => toggle("word")}
        >
          ab
        </button>
        <button
          type="button"
          aria-label="Regular expression"
          title="Regular expression"
          aria-pressed={regex()}
          onClick={() => toggle("regex")}
        >
          .*
        </button>
        <Show
          when={mode() === "all"}
          fallback={
            <>
              <span aria-hidden="true">
                {index() + 1} / {hits().length}
              </span>{" "}
              <span class="spoken" role="status">
                {counted()}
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
            </>
          }
        >
          <input
            aria-label="Directory"
            placeholder="Directory"
            value={directory()}
            onInput={(e) => setDirectory(e.currentTarget.value)}
          />
          <label>
            <input
              type="checkbox"
              disabled={!compared()}
              checked={compared() && changed()}
              onChange={(e) => setChanged(e.currentTarget.checked)}
            />{" "}
            Changed files
          </label>
        </Show>
        <small class="cut" title={status()}>
          {status()}
        </small>
        <button type="button" aria-label="Close search" onClick={close}>
          ×
        </button>
      </div>
    </Show>
  );
  // What a list says as it opens, and each place that a step leads to. It is
  // here before any list, because a new live region is not read.
  const heard = () => {
    const shown = locations.pins().at(-1) ?? locations;
    // The field names a row that is only chosen.
    if (shown.chosen()) return "";
    const list = shown.list();
    const at = list?.locations[shown.index()]?.target;
    const count = list?.locations.length;
    if (at) {
      const line = (at.lines ?? at.base_lines)?.[0]?.[0];
      const place = line ? `${basename(at.path)} line ${line}` : at.path;
      return `${shown.index() + 1} / ${count}${list?.more ? "+" : ""} · ${place}`;
    }
    if (!list || list.pending || list.status?.startsWith("Searching…"))
      return "";
    const places = count === 1 ? "1 place" : `${count} places`;
    return [list.title, places, list.more && "and more", list.status]
      .filter(Boolean)
      .join(" · ");
  };
  const Panel = () => (
    <>
      <div class="spoken" role="status">
        {heard()}
      </div>
      <Show when={locations.list() && !locations.list()?.origin}>
        <LocationPanel locations={locations} viewer={viewer} close={dismiss} />
      </Show>
      <For each={locations.pins()}>
        {(pin) => (
          <NavigationPanel
            locations={pin}
            anchor={anchor}
            viewer={() => viewerOf(pin.list()?.source)}
            close={() => dismissPin(pin)}
          />
        )}
      </For>
    </>
  );
  return {
    commands,
    start,
    all,
    Bar,
    Panel,
    key,
    arrive,
    leave,
    place,
    stop,
  };
}
