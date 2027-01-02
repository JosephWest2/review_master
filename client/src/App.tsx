import {
  batch,
  createEffect,
  createMemo,
  createSignal,
  For,
  Match,
  on,
  onCleanup,
  onMount,
  Show,
  Switch,
  untrack,
} from "solid-js";
import {
  answerName,
  explains,
  Hold,
  putBack,
  Respond,
  ReviewPolicy,
  Summary,
  summaryTexts,
} from "./Answers";
import { appearance } from "./Appearance";
import { activeThing, moves, reads, opens as register } from "./active";
import { agents, same } from "./agents";
import {
  basename,
  type Comparison,
  called,
  checked,
  checkItem,
  covers,
  type Entry,
  type Inbox,
  type Interval,
  type Item,
  type ItemRange,
  inTurn,
  itemRanges,
  type ListSummary,
  removeItem,
  request,
  response,
  rowReplies,
  type Side,
  type Target,
  transient,
  type View,
} from "./api";
import {
  behaves,
  behaviour,
  loadBehaviour,
  readSettings,
  retryBehaviour,
  shortcutOf,
  starting,
  unread,
} from "./behaviour";
import {
  type AsPage,
  Code,
  type Display,
  markdown,
  openRows,
  refreshIndexes,
  type Status,
} from "./Code";
import {
  type Command,
  closes,
  desktop,
  dispatch,
  firstKey,
  is,
  label,
  leaves,
  shown,
  tellZoomKeys,
  tip,
  writable,
  zoomBy,
} from "./commands";
import { feedback } from "./comments/Feedback";
import { within } from "./comments/model";
import { Divider, listHeight, loadSizes, panelWidth, sizes } from "./Divider";
import { Explorer, type ExplorerActions, type Page as Tree } from "./Explorer";
import { type BuildState, type Notice, stream } from "./events";
import {
  capture,
  type Exploration,
  goesOn,
  loadView,
  type Workspace,
} from "./explore";
import { Finder } from "./Finder";
import { followCode } from "./Follow";
import { linked } from "./linked";
import { type Location, locationLists, sameSnapshot } from "./locations";
import { compactWindow, interfaceScale } from "./look";
import { fileMarks } from "./marks";
import { searchTools } from "./Search";
import { secondPane } from "./Second";
import { Selectors } from "./Selectors";
import { shorten, words } from "./Settings";
import { Symbols, type SymbolsFile } from "./Symbols";
import "./explore.css";
import { Icon } from "./Icon";
import { Indexes } from "./Indexes";
import { Launcher } from "./Launcher";
import { readNotes } from "./Markdown";
import { fades } from "./motion";
import {
  closedAt,
  comeBack,
  isCurrent,
  itemPlace,
  leave,
  left,
  link,
  type Place,
  type Position,
  remember,
  returned,
  sound,
  update,
} from "./navigation";
import { hides } from "./noteCard";
import { Keys, Overlay } from "./Overlay";
import { outdated } from "./outdated";
import { Palette } from "./Palette";
import {
  AddItem,
  Note,
  type NoteCard,
  type NoteView,
  Reading,
} from "./Reading";
import { ViewMenu } from "./ViewMenu";
import { records } from "./viewer/links";
import { howMany } from "./viewer/markers";
import {
  type FileInfo,
  type Kind,
  type Layout,
  none,
  type Opened,
  overlaps,
  type Page,
  query,
  Rows,
} from "./viewer/rows";
import { fullPath, reference, writeClipboard } from "./viewer/selection";
import type { Viewer } from "./viewer/target";

type Panel =
  | "finder"
  | "find_symbol"
  | "file_symbols"
  | "settings"
  | "policy"
  | "add"
  | "respond"
  | "commands"
  | "line";
interface Message {
  text: string;
  toast?: "brief" | "failed" | "kept";
  error?: unknown;
  appearance?: string[];
  // Who changed which settings. The next change of the same replaces it.
  repeats?: string;
  // The settings whose change was not saved. Settings takes it down.
  unsaved?: string[];
  // The daemon could not be reached. It goes once the daemon answers again.
  unreached?: boolean;
  // It offers the page that a command opens: a review, or "" for any other.
  opens?: string;
  // The handle that an agent has for that page.
  offers?: string;
  // The session of the agent whose show waits here.
  shows?: string;
  // The review it is about. It goes once that was opened or no longer waits.
  review?: string;
  dismissed?: () => void;
  // It goes after `notify.seconds`. Errors, warnings and what asks the person to
  // do something stay.
  passes?: boolean;
  action?: string;
  run?: () => void;
  // The other answer. Such a message goes with an answer only.
  refuse?: () => void;
  // The repository that this offers an index for.
  offered?: string;
}
// Who changed a setting, as a person says it.
const changer = ({ by, mine }: Notice) =>
  mine
    ? "You"
    : by
        .replace(/^command_line$/, "The command line")
        .replace(/^browser:.*/, "Another window")
        .replace(/^agent:/, "Agent ");
// A value as Settings shows it.
function inWords({ key, choice, after }: NonNullable<Notice["changes"]>[0]) {
  if (shortcutOf(key))
    return (after as string[]).map(shown).join(" ") || "no key";
  if (typeof after === "boolean") return after ? "on" : "off";
  if (typeof after !== "string") return shorten(JSON.stringify(after));
  return choice ? words(after) : shorten(after);
}
// A whole set of colours can change at once. `rvw config log` has them all.
function some(texts: string[], most = 5) {
  const rest = texts.length - most;
  return `${texts.slice(0, most).join(", ")}${rest > 0 ? ` and ${rest} more` : ""}`;
}

export function App() {
  const [view, setView] = createSignal<Workspace>();
  const [shot, setShot] = createSignal<Exploration>();
  const [returnTo, setReturnTo] = createSignal<Place>();
  const [pending, setPending] = createSignal<string>();
  const [watchError, setWatchError] = createSignal("");
  const reviewing = () => (view()?.entry ? (view() as View) : undefined);
  const waiting = () => inbox().queue.filter((e) => e.review.scope === scope());
  const payload = () => shot()?.revision.payload ?? rev()?.payload;
  const git = () => shot()?.git ?? true;
  // Whether a side is the working tree, which can change.
  const live = () => {
    const { head, base } = shot()?.revision.payload ?? {};
    return !!head?.live || !!base?.live;
  };
  // It has only the first file, while the daemon lists all of a very large repository.
  const starts = () => !!shot()?.revision.payload.head.partial;
  const [place, setTarget] = createSignal<Place>();
  // The place the file was opened at. An amendment changes only the target.
  const [openedAt, setOpenedAt] = createSignal<Place>();
  // A jump within loaded rows changes the banner without reopening the file.
  const [arrival, setArrival] =
    createSignal<Pick<Place, "position" | "badge">>();
  function setPlace(next: Place) {
    batch(() => {
      setArrival(next);
      setTarget(next);
      setOpenedAt(next);
    });
  }
  const [source, setSource] = createSignal<Page>();
  const [viewer, setViewer] = createSignal<Viewer>();
  const [inbox, setInbox] = createSignal<Inbox>({
    queue: [],
    history: [],
    repositories: [],
    lists: [],
  });
  const [launcher, setLauncher] = createSignal(
    !link().review_id && !link().exploration_id,
  );
  let seen = sessionStorage.getItem("rvw.launcher") ?? "0";
  let cursor = "";
  const [arrivals, setArrivals] = createSignal(0);
  // What arrived while the launcher was open and has not been on the screen there.
  // The count starts before the first of them, less those that have been.
  const [unseen, setUnseen] = createSignal<string[]>([]);
  let met = 0;
  function rememberSeen(position: string) {
    seen = position;
    met = 0;
    try {
      sessionStorage.setItem("rvw.launcher", position);
    } catch {
      // This window still tracks arrivals when storage is full.
    }
  }
  function seenLauncher() {
    if (!launcher() || !document.hasFocus() || document.hidden || !cursor)
      return;
    if (unseen().length) return;
    rememberSeen(cursor);
    setArrivals(0);
  }
  function lookedAt(ids: string[]) {
    const left = unseen().filter((id) => !ids.includes(id));
    const n = unseen().length - left.length;
    if (!n) return;
    met += n;
    setArrivals((count) => count - n);
    setUnseen(left);
  }
  createEffect(seenLauncher);
  // Its repositories can have changed without an event.
  createEffect(
    on(launcher, (open) => open && refresh().catch(fail), { defer: true }),
  );
  const [compact, setCompact] = createSignal(compactWindow());
  const [panelChoice, setSidebar] = createSignal<boolean>();
  const sidebar = () =>
    panelChoice() ?? (!compact() && behaviour("viewer.side_panel"));
  const resize = () => {
    // A key can arrive at the new zoom before the resize event. Apply the
    // breakpoint before the viewer tests the pointer.
    const now = compactWindow();
    if (now === compact()) return;
    // Keep a focused filter visible when zoom turns the sidebar into an
    // overlay or back. Hiding it would send the next letter to the reader.
    const keep = document.activeElement?.closest(".workspace > aside");
    batch(() => {
      setCompact(now);
      setSidebar(keep ? true : undefined);
    });
  };
  const dismissSidebar = () => {
    if (compactWindow()) setSidebar(false);
  };
  let aside!: HTMLElement;
  // In a narrow window it covers the code.
  createEffect(() => {
    if (!view() || !compact() || !sidebar()) return;
    register(aside, () => {
      dismissSidebar();
      focusReader();
    });
  });
  const [hidden, setHidden] = starting("viewer.hide_read");
  // "first" is one that opened by itself, over a place that nobody has seen yet.
  const [summary, setSummary] = createSignal<boolean | "revisions" | "first">(
    false,
  );
  // Until a person opens or closes the note of an entry, it is open if its card leaves
  // the lines of the entry in view.
  const [noteView, setNoteView] = createSignal<NoteView>();
  const [noteRoom, setNoteRoom] = createSignal(false);
  let noteCard: NoteCard | undefined;
  // Whether the code of the entry is there.
  let noteStands = false;
  const [panel, setPanel] = createSignal<Panel>();
  const [newOnly, setNewOnly] = createSignal(false);
  const [split, setSplit] = createSignal(false);
  const [changes, setChanges] = createSignal(false);
  const [context, setContext] = createSignal(behaviour("viewer.context_lines"));
  const [wrap, setWrap] = createSignal(
    localStorage.getItem("rvw.wrap") === "true",
  );
  const [rendered, setRendered] = createSignal<AsPage>();
  const [display, setDisplay] = createSignal<Display>();
  const documentMode = () => !!display()?.document;
  let openMarkdown = "rendered";
  const startRendered = (lines = false): AsPage => {
    if (openMarkdown === "rendered") return undefined;
    return openMarkdown === "automatic" && !lines ? "automatic" : false;
  };
  // Other lines of a file that is open do not take its source away.
  const stayRendered = () =>
    rendered() === false ? false : startRendered(true);
  const [status, setStatus] = createSignal<Status>({ text: "" });
  const [indexes, setIndexes] = createSignal<Side>();
  const [indexChange, setIndexChange] = createSignal(0);
  // When each of these last opened. The place that a load brings closes what was
  // open when it was asked for. What a person opened since stays, and with it
  // what they typed.
  const openSince = { panel: 0, summary: 0, indexes: 0, launcher: 0, side: 0 };
  const opens = { panel, summary, indexes, launcher, side: sidebar };
  for (const name of Object.keys(opens) as (keyof typeof opens)[])
    createEffect(() => {
      if (opens[name]()) openSince[name] = performance.now();
    });
  // A build of an index, whoever started it, and what was said of the last one.
  const [building, setBuilding] = createSignal("");
  const builds = new Map<string, BuildState>();
  function build(now: BuildState, restarted: boolean) {
    setBuilding(
      now.running
        ? "Building index… · "
        : now.waits
          ? "Index build waiting… · "
          : "",
    );
    const going = (state: BuildState) => state.running || state.waits;
    const last = builds.get(now.repo);
    builds.set(now.repo, now);
    const failed = "An index build failed.";
    const unasked =
      "The automatic index build failed. The parser answers meanwhile.";
    const cut = "The index build ended when Review Master restarted.";
    const old = "The index stays out of date for now.";
    // None of them outlasts what it says.
    const over = [
      ...(going(now) ? [failed, unasked, cut] : []),
      now.gave_up ? "" : old,
    ];
    if (messages().some((m) => over.includes(m.text)))
      setMessages((items) => items.filter((m) => !over.includes(m.text)));
    const passed = (m: Message) =>
      m.offered && !(now.offer && m.offered === now.repo);
    if (messages().some(passed))
      setMessages((all) => all.filter((m) => !passed(m)));
    if (
      now.offer &&
      now.repo === scope() &&
      answered !== now.repo &&
      !messages().some((m) => m.offered)
    )
      offerIndex(now.repo);
    // The panel shows how each one ended.
    if (!last || indexes()) return;
    const { ended } = now;
    const warn = (text: string) =>
      toast(text, "failed", {
        action: text === cut ? "Show" : "Show why",
        run: () => setIndexes(status().side ?? "head"),
      });
    if (restarted) {
      if (going(last) && !going(now)) warn(cut);
    } else if (now.gave_up && !last.gave_up) warn(old);
    else if (ended && ended.id !== last.ended?.id) {
      if (ended.failed) warn(ended.unasked ? unasked : failed);
      else toast("The index is ready.");
    }
  }
  // Another window can answer it too. Then the daemon says that it is over.
  // What it said before it had this answer can still arrive.
  let answered = "";
  function offerIndex(offered: string) {
    const answer = async (action: string, data: object) => {
      answered = offered;
      let saved = false;
      await act(action, data, () => {
        saved = true;
      });
      if (!saved) answered = "";
    };
    const refuse = () =>
      answer("change_settings", {
        repo: offered,
        changes: [{ key: "index.build", value: "never" }],
      });
    const text =
      "Build a precise index of this project and keep it up to date? Definitions and uses become exact. It runs the project's build scripts, such as those of Cargo, Gradle or MSBuild, as building it does.";
    const run = () => answer("build_index", { ...snapshot(), repo: offered });
    setMessages((all) => [
      ...all,
      { text, offered, action: "Build", run, refuse },
    ]);
  }
  // The daemon says only a moment later that the window shows another one.
  createEffect(() => {
    const here = scope();
    setMessages((all) =>
      all.some((m) => m.offered && m.offered !== here)
        ? all.filter((m) => !m.offered || m.offered === here)
        : all,
    );
  });
  function closeNote() {
    // Its edges go with it.
    const within = document.activeElement?.closest(".noteSlot");
    setNoteView(false);
    if (within) focusReader();
  }
  function nextNote({ target }: Place) {
    noteStands = false;
    // Only lines of its own have to be there before it can open.
    const lines = target?.lines?.length || target?.base_lines?.length;
    setNoteRoom(!lines && !second.shown());
    const opens = behaviour("viewer.expand_notes") && !search.open();
    setNoteView(opens ? undefined : false);
  }
  function fitNote(landed = false) {
    const first = landed && !noteStands;
    noteStands ||= landed;
    if (!noteStands || noteView() !== undefined) return;
    const card = noteCard?.box();
    if (!card) return;
    const hidden = hides(card, display());
    const room = hidden === undefined ? first || noteRoom() : !hidden;
    setNoteRoom(room);
  }
  function toggleIndexes() {
    setSummary(false);
    if (indexes()) {
      setIndexes();
      focusReader();
    } else setIndexes(status().side ?? "head");
  }
  function toggleSummary() {
    setIndexes();
    setSummary(!summary());
  }
  const [offline, setOffline] = createSignal("");
  const [messages, setMessages] = createSignal<Message[]>([]);
  // Whether the reviews have been read at all.
  const [initialized, setInitialized] = createSignal(false);
  const [ready, setReady] = createSignal(false);
  const [comparedBase, setComparedBase] = createSignal<string>();
  const [touched, setTouched] = createSignal<{
    at: Comparison;
    ids: string[];
    // The snapshot has no files at all.
    empty: boolean;
  }>();
  const [explorer, setExplorer] = createSignal<ExplorerActions>();
  let compare: (() => void) | undefined;
  let started: Promise<void> | undefined;
  let navigation = 0,
    refreshId = 0,
    checking = false,
    focusNext = false;
  // What had the focus when a person asked for the content on its way.
  let focusFrom: Element | null = null;
  const entry = () => view()?.entry;
  const review = () => entry()?.review;
  const rev = () => view()?.revision;
  const items = () => rev()?.items ?? [];
  // What depends only on the open file reads this. An amendment gives the
  // place another target, which would run it again.
  const path = createMemo(() => place()?.target?.path);
  const checkedId = () => place()?.target?.checked?.id;
  // A jump keeps the reading-list position but does not make the new file
  // checkable. An amendment can also reuse the ID for a different target.
  const selectedItem = createMemo(() => {
    const here = place();
    const id = here?.item ?? here?.reading?.id;
    if (!id) return;
    const target = here?.item ? here.target : here?.reading?.target;
    return items().find(
      (i) => i.id === id && JSON.stringify(i.target) === JSON.stringify(target),
    );
  });
  const selectedId = createMemo(() => selectedItem()?.id);
  const current = () => (place()?.item ? selectedItem() : undefined);
  const compared = createMemo(() =>
    place()?.base_revision === undefined
      ? !!payload()?.base
      : place()?.base_revision !== null,
  );
  const num = () => rev()?.revision ?? 1;
  const base = () =>
    place()?.base_revision === undefined
      ? payload()?.base?.requested
      : place()?.base_revision
        ? `Revision ${place()?.base_revision}`
        : undefined;
  const destination = () =>
    review()
      ? { review_id: review()?.id ?? "", revision: num() }
      : {
          repo: scope(),
          exploration_id: snapshot().exploration_id,
          list_id: listId(),
        };
  // One of the repository's reading lists. A review has only its own.
  const listId = () => (review() ? undefined : shot()?.list_id);
  const snapshot = createMemo<Comparison>(
    () => ({
      review_id: place()?.review_id,
      revision: place()?.revision,
      base_revision: place()?.base_revision,
      exploration_id: place()?.exploration_id,
    }),
    {},
    { equals: (a, b) => JSON.stringify(a) === JSON.stringify(b) },
  );
  // A version that was found while this one stays on screen. Another snapshot on
  // screen ends it.
  const [found, setFound] = createSignal<{
    from: Comparison;
    exploration_id?: string;
    since: number;
    stays: boolean;
  }>();
  const newer = () => {
    const next = found();
    return next?.from === snapshot() ? next : undefined;
  };
  // Who looks for a file or a text finds what is there now.
  const newest = createMemo<Comparison>(
    () => {
      const next = newer();
      const exploration_id = next?.exploration_id;
      return next ? { ...snapshot(), exploration_id } : snapshot();
    },
    {},
    { equals: sameSnapshot },
  );
  // The explorer reads another version than the one on screen when a person goes
  // to it, not each time that one comes.
  const [looked, setLooked] = createSignal<Record<"from" | "at", Comparison>>();
  const goesTo = () => setLooked({ from: snapshot(), at: newest() });
  const listed = createMemo<Comparison>(
    () => {
      const last = looked();
      return last?.from === snapshot() ? last.at : snapshot();
    },
    {},
    { equals: sameSnapshot },
  );
  // Only reload the tree when its query or the list's file membership
  // changes. In particular a check, title edit or note leaves it intact.
  const scope = createMemo(() => review()?.scope ?? shot()?.repo ?? "");
  // The button to the launcher, and what the bar names beside it.
  const repository = () => view()?.repository || "rvw";
  const title = () => {
    if (review()) return rev()?.title;
    const list = shot()?.list_title;
    // What a list is called that the reader began.
    return list === "Reading list" ? undefined : list;
  };
  const membership = createMemo(() =>
    JSON.stringify([listId(), items().map((i) => [i.id, i.target.path])]),
  );
  const [painted, setPainted] = createSignal<Comparison>();
  const deferTree = createMemo(
    () =>
      (starts() && sameSnapshot(listed(), snapshot())) ||
      (!!place()?.target &&
        !place()?.target?.missing &&
        painted() !== snapshot()),
  );
  const chosen = createMemo(() =>
    JSON.stringify([
      snapshot().review_id,
      snapshot().revision,
      payload()?.head.requested,
      base(),
    ]),
  );
  const [hideMarked, setHideMarked] = starting("explorer.hide_read");
  const {
    marks: readFiles,
    mark: markFile,
    changed: marked,
  } = fileMarks(
    createMemo(() => {
      if (!compared() || deferTree()) return [];
      const [here, there] = [snapshot(), listed()];
      return sameSnapshot(here, there) ? [here] : [here, there];
    }),
    () => scope() + chosen(),
  );
  // The file in the pane that the keys act in.
  const symbolsFile = (): SymbolsFile | undefined => {
    const beside = second.active() === "second" && second.shown();
    if (beside) {
      const { path, side } = beside;
      return { path, side, previous: second.page()?.previous, second: true };
    }
    const page = source();
    const at = page?.path ?? path();
    return at ? { path: at, previous: page?.previous } : undefined;
  };
  // The changed file on screen, unless the reading list has it, whose entries are
  // checked off instead.
  const markable = () => {
    if (!compared()) return;
    const page = source();
    const at = page ? page.status && page.path : path();
    const own = (i: Item) => i.target.path === at || i.target.path === path();
    return at && !items().some(own) ? at : undefined;
  };
  const isMarked = (path: string) => readFiles(snapshot()).read.has(path);
  async function toggleMark(path: string) {
    const read = !isMarked(path);
    const save = markFile(snapshot(), path, read);
    const { read: all, total } = readFiles(snapshot());
    const count = total ? ` · ${all.size} of ${total}` : "";
    toast(`${read ? "Marked as read" : "No longer marked as read"}${count}`);
    try {
      await save;
      return true;
    } catch (e) {
      toast(reason(e), "failed");
    }
  }
  // A base destination overrides New only for this visit, not the next file.
  const [baseVisit, setBaseVisit] = createSignal(false);
  const showingNew = () => newOnly() && !baseVisit();
  const splits = (now: Shown) => (now.newOnly ? now.baseVisit : now.split);
  const layoutNow = () => ({
    newOnly: newOnly(),
    split: split(),
    changes: changes(),
    baseVisit: baseVisit(),
  });
  const showingSplit = () => splits(layoutNow());
  function arrive(next: Place) {
    const range = next.range ?? next.kept;
    const base = range
      ? range.side === "base"
      : !!next.target?.base_lines?.length ||
        (next.target?.base_lines?.length === 0 &&
          next.position?.side === "base");
    // A place that was shown before comes back as it was.
    setBaseVisit(next.baseVisit ?? base);
    if (
      next.baseVisit === undefined &&
      !next.changes &&
      base &&
      (newOnly() || next.item)
    )
      setChanges(false);
    session.leave();
    search.arrive(next.match);
    setPlace(next);
    if (next.opened) opened()[1](next.opened);
  }
  const layout = () => ({
    layout:
      compared() && showingNew()
        ? ("new" as const)
        : showingSplit()
          ? ("split" as const)
          : ("unified" as const),
    changes_only: compared() && changes(),
    ...(compared() && changes() && { context: context() }),
  });
  // The lines that New only and Changes only leave out and were opened. They stay
  // open in any layout and while the new file changes, and fold with another file.
  // Back to a place opens those it had.
  const opened = createMemo(on(path, () => createSignal(none)));
  // Those that this layout leaves out, if any.
  const used = (open: Opened, shown: Layout) =>
    (shown.layout === "new" && open.removed.length) ||
    (shown.changes_only && open.unchanged.length)
      ? open
      : undefined;
  function inputAt(at: Comparison) {
    const target = place()?.target;
    if (!target) return;
    const shown = layout();
    const open = opened()[0]();
    return {
      ...query(at, target, shown, !place()?.item),
      expanded: used(open, shown),
    };
  }
  const input = createMemo(() => inputAt(snapshot()));
  // Reads what another version shows here, so that the code does not go away
  // until its rows are there.
  async function readAhead(at: Comparison, kept?: number) {
    const wanted = inputAt(at);
    const here = viewer()?.position();
    if (!wanted || !here) return;
    const rows = openRows(wanted);
    try {
      const row = kept
        ? await rows.destination("head", kept)
        : await rows.destination(here.side, here.line);
      if (kept && row !== undefined)
        await rows.ensure(row - Rows.pageSize, row + Rows.pageSize);
      return rows;
    } catch {
      // The page says itself what is wrong when it opens them.
    }
  }
  const active = () =>
    review()?.status === "pending" || review()?.status === "responded";
  const editable = () =>
    (!!view() && !review()) ||
    (active() && rev()?.revision === review()?.latest_revision);
  const canAnswer = () => active() && !view()?.response;
  const policyWarning = () => {
    const revision = reviewing()?.revision;
    if (revision?.payload.policy_notice) return "Policy files changed";
    if (revision?.warnings.length) return "Review warnings";
  };
  function notify(text: string, passes = true) {
    setMessages((messages) => [...messages, { text, passes }]);
  }
  // Another build of the app has taken the place of the daemon. Each page says so
  // once. The shell of the window stays the old one through a load, so there it is
  // said again until the person has dismissed it.
  let told = desktop && !!sessionStorage.getItem("rvw.updated");
  function updated() {
    if (told) return;
    told = true;
    const text = desktop
      ? "Review Master was updated. Close this window and open it again to use the new version. Comment drafts are kept."
      : "Review Master was updated. Reload this page to use the new version. Comment drafts are kept.";
    const dismissed = () =>
      desktop && sessionStorage.setItem("rvw.updated", "told");
    setMessages((messages) => [...messages, { text, dismissed }]);
  }
  // Every read fails for the same reason in a browser that is not paired.
  const repeats = (text: string) => !!offline() && text.endsWith(offline());
  const reason = (e: unknown) => (e instanceof Error ? e.message : String(e));
  // What it returns takes the message back.
  const fail = (e: unknown) => {
    const unreached = e instanceof TypeError;
    const message = { text: reason(e), unreached, error: e };
    // Choices that were lost together share one.
    setMessages((messages) =>
      messages.some((m) => m.error === e) ? messages : [...messages, message],
    );
    return () => setMessages((items) => items.filter((m) => m !== message));
  };
  // A new toast replaces the one on screen. A kept one stays until dismissed.
  // It comes first and in view, because the stack of notices can scroll.
  let notices!: HTMLElement;
  let toastTimer: number | undefined;
  onCleanup(() => clearTimeout(toastTimer));
  function toast(
    text: string,
    kind: Message["toast"] = "brief",
    next?: Pick<Message, "action" | "run">,
  ) {
    const clear = () =>
      setMessages((items) =>
        items.filter(
          (m) => !m.toast || (m.toast === "kept" && m.text !== text),
        ),
      );
    clearTimeout(toastTimer);
    clear();
    setMessages((items) => [{ text, toast: kind, ...next }, ...items]);
    notices.scrollTop = 0;
    if (kind === "brief")
      toastTimer = window.setTimeout(clear, behaviour("notify.brief_ms"));
  }
  // The key and the button choose for this browser, until the setting changes.
  let wrapSetting = localStorage.getItem("rvw.wrap.setting") ?? "false";
  const look = appearance(
    (text, keys) => {
      const run = () => {
        look.find(keys.length === 1 ? keys[0] : "");
        modal("settings");
      };
      setMessages((messages) => [
        ...messages.filter((m) => m.unsaved?.join() !== keys.join()),
        { text, unsaved: keys, action: "Show", run },
      ]);
    },
    (settled) =>
      setMessages((messages) =>
        messages.filter((m) => !m.unsaved || !settled(m.unsaved)),
      ),
    scope,
    (on) => {
      if (String(on) === wrapSetting) return;
      wrapSetting = String(on);
      localStorage.setItem("rvw.wrap.setting", wrapSetting);
      if (wrap() !== on) toggleWrap();
    },
  );
  createEffect(on(scope, () => void look.load(), { defer: true }));
  createEffect(on(interfaceScale, resize, { defer: true }));
  createEffect(tellZoomKeys);
  const second = secondPane(
    snapshot,
    scope,
    viewer,
    () => focusReader(),
    wrap,
    () => !!offline(),
    () => void follow.follow("definition"),
    () => follow.moved("second"),
    visit,
    fail,
  );
  // The footer names the line that the Comment button takes.
  const named = createMemo(() => {
    const [here, beside] = [status().text, second.status().text];
    const v = second.reading(true);
    return v && v === second.viewer() ? beside : here;
  });
  createEffect(
    on(
      () => behaviour("viewer.context_lines"),
      (lines) => {
        if (place() && layout().changes_only) preserve(() => setContext(lines));
        else setContext(lines);
      },
      { defer: true },
    ),
  );
  let discussion: { id: number; show: () => void } | undefined;
  const comments = feedback(
    view,
    snapshot,
    viewer,
    source,
    () => active() || (!!view() && !review()),
    refresh,
    fail,
    (at, a, show) => {
      // A comment on the entry that the person is at leads to that entry.
      const item = selectedItem();
      const own =
        item &&
        sameSnapshot(at, snapshot()) &&
        onScreen(item, a.side) &&
        within(a, item.target);
      visit(
        at,
        {
          target: {
            path: a.path,
            // A file-level comment still selects a side, with no line range.
            [a.side === "base" ? "base_lines" : "lines"]: a.lines
              ? [a.lines]
              : [],
          },
          column: a.columns?.[0],
          lastColumn: a.columns?.[1],
        },
        undefined,
        own ? item : undefined,
      );
      discussion = { id: navigation, show };
    },
    second,
  );
  // Calls `go` in a while, unless nobody can see the notices or the pointer or the
  // focus is on them. What it returns stops that.
  function later(ms: number, go: () => void) {
    let timer: number;
    const wait = () => {
      timer = window.setTimeout(() => {
        if (document.hidden || notices.matches(":hover, :focus-within")) wait();
        else go();
      }, ms);
    };
    wait();
    return () => clearTimeout(timer);
  }
  // `rvw config undo` still takes the change back.
  function passing(message: Message) {
    later(behaviour("notify.setting_ms"), () =>
      setMessages((items) => items.filter((m) => m !== message)),
    );
    return message;
  }
  function setting(event: Notice) {
    if (event.file_diagnostics) {
      void look.load();
      void look.refresh();
      return;
    }
    const panes = sizes.filter((pane) =>
      event.changes?.some((c) => c.key === pane.key),
    );
    if (panes.length) void loadSizes().catch(fail);
    const place = "viewer.second_pane";
    if (event.changes?.some((c) => c.key === place)) void loadBehaviour();
    if (
      event.changes?.length &&
      event.changes.every(
        ({ key }) => key === place || panes.some((pane) => pane.key === key),
      ) &&
      event.by.startsWith("browser:")
    )
      return;
    if (event.changes?.some((c) => look.includes(c.key))) void look.load();
    if (event.changes?.length) void look.refresh();
    if (event.changes?.some((c) => c.key === follow.setting))
      follow.settings().catch(fail);
    if (event.changes?.some((c) => behaves(c.key))) void loadBehaviour();
    if (event.name === "settings.warning") {
      const text = `Policy warning · ${event.repo ?? ""} ${JSON.stringify(event.warnings ?? event)}`;
      setMessages((messages) => [...messages, { text }]);
      return;
    }
    const changes = event.changes;
    const text = `${changer(event)} changed ${some(
      (changes ?? []).map((c) => {
        const id = shortcutOf(c.key);
        // The provider's address can hold a private path.
        const value = c.key === "assistant.address" ? "" : ` → ${inWords(c)}`;
        return `${id ? label(id) : (c.label ?? c.key)}${value}${c.scope ? ` · ${c.scope}` : ""}`;
      }),
    )}`;
    if (
      changes?.length &&
      changes.every((c) => look.includes(c.key) || shortcutOf(c.key)) &&
      event.by.startsWith("browser:")
    ) {
      // Trying several fonts or keys in succession replaces the previous choice.
      // Its Undo would conflict with the new value, so keep the current one.
      const keys = changes.map((c) => c.key);
      setMessages((messages) => [
        ...messages.filter(
          (m) => !m.appearance?.some((key) => keys.includes(key)),
        ),
        passing({
          text,
          appearance: keys,
          action: "Undo",
          run: () => act("undo_settings", { id: event.id }),
        }),
      ]);
      return;
    }
    // Only the last of several steps can be undone, so that one is offered.
    const repeats = JSON.stringify([
      event.by,
      ...(changes ?? []).map((c) => [c.scope, c.key]),
    ]);
    const notice = passing({
      text,
      repeats,
      action: "Undo",
      run: () => act("undo_settings", { id: event.id }),
    });
    setMessages((messages) => [
      ...messages.filter((m) => m.repeats !== repeats),
      notice,
    ]);
  }
  const waits = (id: string) =>
    inbox().queue.find((e) => e.review.id === id && !e.opened);
  // The launcher tells of them, until each was on the screen there.
  const news = createMemo(() => [
    ...new Set(
      [...unseen(), ...messages().map((m) => m.review ?? "")].filter(waits),
    ),
  ]);
  async function announce({ review: r }: Entry) {
    const blocking = r.mode === "blocking";
    const keys = [
      blocking ? "notify.blocking" : "notify.non_blocking",
      "notify.desktop_alerts",
    ];
    let told = blocking,
      alerts = true;
    try {
      let rows = await readSettings(keys);
      if (rows.some((s) => s.overrides))
        rows = await readSettings(keys, r.scope);
      [told, alerts] = keys.map(
        (key) => rows.find((s) => s.key === key)?.value === true,
      );
    } catch {
      // A review an agent waits on is worth a notice without its settings.
    }
    if (!told) return;
    if (!waits(r.id)) return;
    const title = () => {
      const { mode, title, latest_revision: n } = waits(r.id)?.review ?? r;
      const kind = mode === "blocking" ? "Blocking review" : "New review";
      const changes =
        mode === "blocking" ? `${kind} · New changes` : "New changes";
      return `${n > 1 ? changes : kind} · ${title}`;
    };
    setMessages((messages) => [
      ...messages.filter((m) => m.review !== r.id),
      {
        review: r.id,
        passes: true,
        get text() {
          return title();
        },
        action: "Open",
        run: () => open({ review_id: r.id }),
      },
    ]);
    if (
      alerts &&
      "Notification" in window &&
      Notification.permission === "granted"
    ) {
      const alert = new Notification(title(), { body: r.scope, tag: r.id });
      alert.onclick = () => {
        window.focus();
        open({ review_id: r.id });
      };
    }
  }
  // A command such as `rvw open` brings another page into this window. While
  // someone types, the rest of their text would run as keys there.
  function typing() {
    const field = document.activeElement;
    return (
      document.hasFocus() &&
      (field instanceof HTMLTextAreaElement ||
        (field instanceof HTMLInputElement && writable(field) && !!field.value))
    );
  }
  // The page on its way here. Typing that begins before it arrives stops it.
  let coming = "";
  function opening(e: Event) {
    const path = (e as CustomEvent<string>).detail;
    coming = path;
    if (typing()) {
      e.preventDefault();
      offer();
    }
  }
  function typed() {
    if (!coming || !typing()) return;
    offer();
    document.dispatchEvent(new Event("rvw-stay"));
  }
  function offer() {
    const path = coming;
    coming = "";
    const id = /^\/r\/(rv_\w+)/.exec(path)?.[1] ?? "";
    const { queue, history } = inbox();
    const title = [...queue, ...history].find((e) => e.review.id === id)?.review
      .title;
    const view = /#view=(vw_\w+)/.exec(path)?.[1];
    const go = () => location.assign(path);
    setMessages((messages) => [
      ...messages.filter((m) => m.opens === undefined),
      {
        text: `Ready to open · ${title ?? (id || "Another page")}`,
        opens: id,
        passes: true,
        action: "Open",
        offers: view,
        run: () =>
          view ? request("viewer_open", { view }).then(go, fail) : go(),
      },
    ]);
    const say = (text: string) =>
      setMessages((messages) =>
        messages.map((m) =>
          m.opens === id && m.offers === view ? { ...m, text } : m,
        ),
      );
    const exploration_id = /#explore=(\w+)/.exec(path)?.[1];
    type Who = { repo: string; agent: string; title?: string };
    if (view)
      request<Who>("viewer_offered", { view }).then(
        ({ repo, agent, title: list }) => {
          const what = [title ?? basename(repo), list].filter(Boolean);
          say(`${called(agent)} wants to show ${what.join(" · ")}`);
        },
        () => {},
      );
    else if (exploration_id)
      request<{ repo: string }>("get_exploration", { exploration_id }).then(
        ({ repo }) => say(`Ready to open · ${basename(repo)}`),
        () => {},
      );
  }
  // An agent hears that its page is offered for as long as this request lasts. It ends
  // with the notice or with this page, and the notice ends with it.
  const offered = createMemo(() => messages().find((m) => m.offers)?.offers);
  createEffect(() => {
    const view = offered();
    if (!view) return;
    const held = new AbortController();
    onCleanup(() => held.abort());
    request("viewer_offer", { view }, held.signal)
      .catch(() => {})
      .then(() =>
        setMessages((messages) => messages.filter((m) => m.offers !== view)),
      );
  });
  // Only a response sent from this reader should take it back to the launcher.
  const deliveryKey = "rvw.awaitingDelivery";
  let awaitingDelivery = sessionStorage.getItem(deliveryKey);
  // A newly opened tab can inherit a copy of its opener’s session storage.
  const [pageLoad] = performance.getEntriesByType(
    "navigation",
  ) as PerformanceNavigationTiming[];
  if (awaitingDelivery && pageLoad?.type !== "reload") trackDelivery(null);
  function trackDelivery(answer: string | null) {
    awaitingDelivery = answer;
    try {
      if (answer) sessionStorage.setItem(deliveryKey, answer);
      else sessionStorage.removeItem(deliveryKey);
    } catch {
      // A full storage area still allows navigation in this document.
    }
  }
  function completed(entry: Entry | undefined) {
    if (!awaitingDelivery) return false;
    const review = entry?.review;
    const same =
      review && awaitingDelivery === `${review.id}/${review.latest_revision}`;
    if (same && entry?.held) return false;
    trackDelivery(null);
    return !!same && review.status === "responded" && !!review.response;
  }
  async function afterAnswer() {
    const place = behaviour("review.after_answer");
    if (place === "stay") return;
    if (place === "next_review" && !initialized()) {
      // After a reload the review can arrive before the queue.
      const here = navigation;
      await refresh().catch(fail);
      if (navigation !== here) return;
    }
    // The queue has blocking reviews first, then the newest.
    const next = inbox().queue.find((e) => e.review.id !== review()?.id);
    if (place === "next_review" && next) open({ review_id: next.review.id });
    else setLauncher(true);
  }
  let latestRefresh: Promise<void>;
  function refresh() {
    latestRefresh = loadState(++refreshId);
    return latestRefresh;
  }
  async function loadState(id: number): Promise<void> {
    const shown = place();
    const list = listId();
    const title = shot()?.list_title;
    const after = seen;
    const [next, updated] = await Promise.all([
      request<Inbox & { cursor: string; arrivals: number }>("inbox", { after }),
      shown ? loadView(shown, list) : undefined,
    ]);
    if (refreshId !== id) return latestRefresh;
    // The launcher may have been opened and closed during this request.
    if (after !== seen) return refresh();
    cursor = next.cursor;
    if (!next.arrivals && cursor !== seen) rememberSeen(cursor);
    setArrivals(next.arrivals - met);
    if (initialized() && launcher()) {
      const known = [...inbox().queue, ...inbox().history];
      const ids = next.queue
        .map((e) => e.review.id)
        .filter((id) => !known.some((e) => e.review.id === id));
      setUnseen((all) => [...all, ...ids]);
    }
    if (initialized())
      for (const item of next.queue) {
        const r = item.review;
        if (
          !inbox().queue.some(
            (e) =>
              e.review.id === r.id &&
              e.review.latest_revision === r.latest_revision,
          ) &&
          !inbox().history.some(
            (e) =>
              e.review.id === r.id &&
              e.review.latest_revision === r.latest_revision,
          )
        )
          void announce(item);
      }
    setInbox(next);
    // One that was answered, withdrawn or opened is no news.
    lookedAt(unseen().filter((id) => !waits(id)));
    setMessages((messages) =>
      messages.filter((m) => {
        // Another window took the removal back.
        if (next.lists.some((l) => m.repeats === `removed ${l.list_id}`))
          return false;
        const about = m.review || m.opens;
        if (!about) return true;
        const e = [...next.queue, ...next.history].find(
          (e) => e.review.id === about,
        );
        // A command can also open a review that has its answer.
        if (m.opens) return e?.review.status !== "withdrawn";
        // An answer that can be undone brings the notice back.
        return e?.review.status === "pending" && !e.opened;
      }),
    );
    setInitialized(true);
    seenLauncher();
    if (
      updated &&
      shown?.list === place()?.list &&
      shown?.exploration_id === place()?.exploration_id &&
      shown?.review_id === place()?.review_id &&
      shown?.revision === place()?.revision
    ) {
      const old = current();
      const at = readerRange();
      const options = rev()?.options;
      if (
        options &&
        JSON.stringify(options) ===
          JSON.stringify(updated.view.revision.options)
      )
        updated.view.revision.options = options;
      const { shot: now } = updated;
      const gone = !!list && now?.list_id !== list;
      batch(() => {
        // With the entries of another list comes all of it. The code stays, as the
        // person can be reading or writing there.
        if (!review() && (gone || now?.list_title !== title)) setShot(now);
        setView(updated.view);
        if (gone) removed(scope(), list, title, true);
        else if (old && !current()) amended(old, at);
      });
      if (completed(updated.view.entry)) void afterAnswer();
    }
  }
  // An agent's new list opens one of its entries a moment after it came. Then there
  // is nothing to select again.
  const listChanged = "The list changed. Select an item again to check it off.";
  let telling = 0;
  onCleanup(() => clearTimeout(telling));
  createEffect(() => {
    if (current())
      setMessages((all) =>
        all.some((m) => m.text === listChanged)
          ? all.filter((m) => m.text !== listChanged)
          : all,
      );
  });
  // An amendment that leaves the reader's range in place keeps the item. The
  // file stays open and only takes over the ranges.
  function amended(old: Item, range: Place["range"]) {
    const here = place();
    const target = items().find((i) => i.id === old.id)?.target;
    const lines = range?.side === "base" ? target?.base_lines : target?.lines;
    if (
      !here ||
      !range ||
      target?.path !== old.target.path ||
      !lines?.some(([a, b]) => a === range.first && b === range.last)
    ) {
      clearTimeout(telling);
      telling = window.setTimeout(() => {
        const said = messages().some((m) => m.text === listChanged);
        if (!current() && !said) notify(listChanged, false);
      }, 2000);
      return;
    }
    const next = {
      ...here,
      target,
      kept: range,
      // A rendered document has no line of its own to open again at.
      position: here.position ?? { side: range.side, line: range.first },
    };
    setTarget(next);
    update(state(next));
    toast("The ranges of this item changed.");
  }
  async function act(action: string, data: object, done?: () => void) {
    try {
      await request(action, data);
      done?.();
      await refresh();
    } catch (error) {
      fail(error);
      refresh().catch(fail);
    }
  }
  function closePanel() {
    document.querySelector<HTMLElement>(".reviewSettings :focus")?.blur();
    setPanel(undefined);
  }
  // The code, the document or what is said in their place.
  function focusReader() {
    second.toMain();
    const reader =
      viewer() ??
      display()?.document ??
      document.querySelector<HTMLElement>(".readingSurface > .empty");
    reader?.focus();
  }
  function closeLauncher() {
    setLauncher(false);
    focusReader();
  }
  function modal(name: Panel) {
    setSummary(false);
    setPanel(name);
  }
  function answer() {
    // What is typed in a comment that is open is a draft from here on.
    comments.close(false);
    modal("respond");
  }
  const scrolled = (here: Place) => {
    const doc = display()?.document;
    if (doc || !display()) return doc?.scrolled() ?? here.scrolled;
  };
  function state(here: Place, column?: number): Place {
    const opens = rendered();
    const position = viewer()?.position() ?? here.position;
    const active = position?.active;
    const landed = arrival()?.position?.active;
    const atDestination =
      active &&
      landed &&
      active.side === landed.side &&
      active.line === landed.line &&
      (column ?? active.column) === landed.column;
    return {
      ...here,
      position:
        active && column !== undefined
          ? { ...position, active: { ...active, column } }
          : position,
      badge: atDestination ? arrival()?.badge : undefined,
      changes: changes(),
      split: split(),
      newOnly: newOnly(),
      baseVisit: baseVisit(),
      rendered:
        typeof opens === "boolean" ? opens : display() && documentMode(),
      scrolled: scrolled(here),
      opened: opened()[0](),
      match: search.place(),
    };
  }
  // A selection can supply a different name than the pointer. Capture it
  // before a list takes the pointer away. Later steps in a list start from the
  // last visit, not the original lookup.
  function originFor(column?: number) {
    const id = navigation;
    const here = place();
    const from = here && state(here, column);
    return () => (id === navigation ? from : undefined);
  }
  function save(from?: Place) {
    const here = place();
    if (here) update(from ?? state(here));
  }
  type Shown = Pick<Place, "newOnly" | "split" | "changes" | "baseVisit">;
  function show({ newOnly, split, changes, baseVisit }: Shown) {
    if (newOnly !== undefined) setNewOnly(newOnly);
    if (split !== undefined) setSplit(split);
    if (changes !== undefined) setChanges(changes);
    if (baseVisit !== undefined) setBaseVisit(baseVisit);
  }
  // The rendered document takes the keys that the code takes.
  const reader = () => viewer() ?? display()?.document;
  // These act on what is on screen. One that comes while something loads waits
  // for it, and for those before it, so that quick presses end where slow ones
  // do. The toolbar shows at once what they lead to. Buttons press them too.
  interface Key {
    kind: "layout" | "comparison" | "step" | "reload";
    run: () => void;
    // When it was pressed.
    asked?: number;
    look?: (now: Look) => Partial<Look>;
    // A button says which layout, and that also holds for the next comparison.
    button?: boolean;
  }
  // `on` is undefined where only a load can bring a comparison.
  type Look = Required<Shown> & { on?: boolean; against?: string };
  const [keys, setKeys] = createSignal<Key[]>([]);
  // The load that is running, and the key it is for, which is still in `keys`.
  let loading:
    | {
        id: number;
        since: number;
        // When a person or an agent chose the place that it brings.
        asked: number;
        key?: Key;
        travels?: boolean;
        // It only looks for changes yet, and then takes over what is on screen.
        looks?: boolean;
      }
    | undefined;
  // The revision that the running load was chosen for. Whatever runs next, or
  // nothing, starts without one.
  const [asked, setAsked] = createSignal<number>();
  function runs(load?: NonNullable<typeof loading>) {
    loading = load;
    setAsked();
  }
  // What a load that starts now goes on with. Any other one is a new choice.
  let acting: { key?: Key; asked?: number } | undefined;
  const askedNow = () => acting?.asked ?? performance.now();
  const busy = () => !!loading || keys().length > 0;
  const lookNow = (): Look => ({
    ...layoutNow(),
    on: compared() || undefined,
    against: base(),
  });
  const after = (now: Look, key: Key) => ({ ...now, ...key.look?.(now) });
  const ahead = createMemo(() => keys().reduce(after, lookNow()));
  const awaits = (kind: Key["kind"]) => keys().some((key) => key.kind === kind);
  function press(key: Key) {
    // A load that gets no answer does not hold up the next step for good.
    const late =
      loading &&
      key.kind === "step" &&
      performance.now() - loading.since > 10_000;
    focusFrom = document.activeElement;
    if (late) {
      if (awaits("comparison"))
        fail("The comparison took too long. Choose it again.");
      stop();
    }
    setKeys((keys) => [...keys, { ...key, asked: askedNow() }]);
    settle();
    // The step led nowhere. Load the place that the address names again.
    if (late && !loading && !launcher() && !isCurrent()) reopen();
  }
  const done = (key?: Key) =>
    setKeys((keys) => (key ? keys.filter((other) => other !== key) : keys));
  function settle() {
    if (launcher()) setKeys([]);
    for (let key = nextKey(); key; key = nextKey()) {
      try {
        goOn({ key, asked: key.asked }, key.run);
      } finally {
        if (!isFor(key)) done(key);
      }
    }
  }
  // The first one, unless it has to wait.
  function nextKey(): Key | undefined {
    const [key] = keys();
    if (!loading || (loading.looks && key?.kind === "layout")) return key;
  }
  const isFor = (key: Key) => loading?.key === key;
  function goOn<T>(from: NonNullable<typeof acting>, act: () => T) {
    acting = from;
    try {
      return act();
    } finally {
      acting = undefined;
    }
  }
  function landed() {
    const key = loading?.key;
    runs();
    done(key);
    settle();
  }
  function failed(id: number, error: unknown) {
    const takeBack = fail(error);
    if (loading?.id === id) landed();
    return takeBack;
  }
  // Another place overtakes a load and the steps after it. The layout and the
  // comparison that were asked for still count there.
  function moveOn() {
    if (!acting) {
      focusFrom = document.activeElement;
      runs();
      setReloading();
      setKeys((keys) =>
        keys.filter(({ kind }) => kind === "layout" || kind === "comparison"),
      );
      queueMicrotask(settle);
    }
    return ++navigation;
  }
  function begin() {
    const load: NonNullable<typeof loading> = {
      id: moveOn(),
      since: performance.now(),
      asked: askedNow(),
      key: acting?.key,
    };
    runs(load);
    return load;
  }
  // A comparison chosen by name takes the place of those before it. A layout
  // stays, unless it came where they had left none to choose. A place with a
  // layout of its own takes the place of all.
  function drop(all = false) {
    if (acting) return;
    let now = lookNow();
    setKeys((keys) =>
      keys.filter((key) => {
        const { on } = now;
        now = after(now, key);
        if (all || key.kind === "comparison") return false;
        return key.button || on !== false;
      }),
    );
  }
  // A key turns a layout on or off, where there is a comparison.
  function setLayout(button: boolean, next: (now: Shown) => Shown) {
    press({
      kind: "layout",
      button,
      look: (now) => (button || now.on !== false ? next(now) : {}),
      run: () => {
        if (!button && !compared()) return;
        const now = layoutNow();
        const then = next(now);
        const change = () => show(then);
        if (!then.changes === !now.changes) preserve(change);
        else turn("changes", change);
      },
    });
  }
  interface Named {
    name?: string;
    run: () => void;
  }
  function compareWith({ name, run }: Named) {
    drop();
    moveOn();
    press({
      kind: "comparison",
      look: () => ({ on: name !== undefined, against: name }),
      run,
    });
  }
  // Whether the rows of the place are there, or none will come.
  let drawn = true;
  // How long `x` rests once the rows it brought are there, and until when.
  let rest = 0;
  let rests = 0;
  // Whether the rows to come are those of a Reload.
  let rereads = false;
  let drew = () => {};
  let afterLanding = () => {};
  // Some rows never come. While others do, the daemon is only slow.
  const drawing = () =>
    new Promise<void>((done) => {
      drew = done;
      const wait = (seen: number) =>
        setTimeout(
          () => (rowReplies === seen ? done() : wait(rowReplies)),
          2000,
        );
      wait(rowReplies);
    });
  const hasRows = ({ target }: Place) => !!target && !target.missing;
  function move(next: Place, initial = false, from?: Place) {
    const item = selectedItem();
    if (!next.item && item) next.reading = { id: item.id, target: item.target };
    // Filling in the explorer's default file must not cancel a pending open.
    if (!initial) {
      reads();
      moveOn();
      session.cancelOpeningJump();
      save(from);
      if (summary() === "first") setSummary(false);
      if (openSince.side <= askedNow()) dismissSidebar();
    }
    focusNext = !initial;
    drawn = !hasRows(next);
    rest = rests = 0;
    batch(() => {
      nextNote(next);
      setRendered(startRendered());
      setDisplay();
      setReady(false);
      show(next);
      arrive(next);
    });
    if (initial) update(next);
    else remember(next);
  }
  // Whether the lines of an entry, or its range on one side, are those on screen.
  // In a review they belong to the code of its revision, and old ones to its base.
  function onScreen({ target }: Item, side?: Side) {
    if (!snapshot().review_id) return true;
    const own = rev()?.payload;
    const same = (side: "head" | "base") => {
      const [a, b] = [payload()?.[side], own?.[side]];
      return (
        (!!a?.tree && a.tree === b?.tree) ||
        JSON.stringify(a) === JSON.stringify(b)
      );
    };
    if (side !== "base" && !same("head")) return false;
    if (side === "head" || !target.base_lines?.length) return true;
    return snapshot().base_revision === undefined && same("base");
  }
  // The load that brings the comparison of an entry, and the place it goes to.
  let bringing: { load: typeof loading; to: string } | undefined;
  function go(item: Item, itemJump = true, at: Partial<Place> = {}) {
    round = Number.NEGATIVE_INFINITY;
    const { review_id, revision } = snapshot();
    const here = onScreen(item);
    // An entry brings the comparison that its lines are from.
    if (review_id && (!here || item.target.base_lines?.length)) drop();
    if (!here) {
      const own = itemPlace({ review_id, revision }, item);
      const next = { ...own, itemJump, ...at };
      const to = JSON.stringify([own, at.range]);
      // A second press or click does not start it again.
      if (loading && loading === bringing?.load && bringing.to === to) return;
      // An exploration gives the threads other places.
      void open(next, shot() ? undefined : "shown");
      bringing = { load: loading, to };
      return;
    }
    move({ ...itemPlace(snapshot(), item), itemJump, ...at });
  }
  // The viewer counts an item's ranges across both sides.
  function displayed(item: Item, range: ItemRange) {
    const before = range.side === "base" ? (item.target.lines?.length ?? 0) : 0;
    return { ...range, index: before + range.index };
  }
  // The range of an item that a line is in.
  function rangeWith(item: Item, side: Side, line: number) {
    const range = itemRanges(item, {}, {}).find(
      (r) => r.side === side && r.first <= line && line <= r.last,
    );
    return range && displayed(item, range);
  }
  // Where the code already shows these lines, they stay.
  function stays(path: string, side: Side, first: number, last?: number) {
    const page = source();
    const shown = side === "base" ? (page?.previous ?? page?.path) : page?.path;
    return path === shown ? viewer()?.inView(side, first, last) : undefined;
  }
  // A path says that the item is from the snapshot on screen.
  function atRange(range: NonNullable<Place["range"]>, path?: string) {
    const { index, side, first, last } = range;
    const offset = path ? stays(path, side, first, last) : undefined;
    return {
      range: { index, side, first, last },
      pointed: undefined,
      changes: false,
      split: split(),
      baseVisit: undefined,
      match: undefined,
      position: {
        side,
        line: first,
        active: { side, line: first, column: 1, offset },
      },
    };
  }
  // A place that comes closes what lay over the code when it was asked for.
  function uncover(asked: number, summary: false | true | "first" = false) {
    if (openSince.launcher <= asked) setLauncher(false);
    if (openSince.summary <= asked && openSince.indexes <= asked) {
      setSummary(summary);
      setIndexes();
    }
    if (openSince.panel <= asked) closePanel();
  }
  // An agent points at lines of the entry that is open. It stays open. Its note stays
  // closed, or open where the card leaves those lines in view.
  function pointAt({ path, checked, ...target }: Target) {
    const here = place();
    const item = current();
    const side = checked?.side ?? "head";
    const lines = (side === "base" ? target.base_lines : target.lines)?.[0];
    if (!here || !item || !lines || item.target.path !== path) return false;
    if (!onScreen(item, side) || !covers(item.target, side, lines))
      return false;
    const [first, last] = lines;
    const pointed = { side, first, last };
    const closed = noteView() === false;
    const page = stayRendered();
    batch(() => {
      move({
        ...here,
        ...atRange({ index: 0, ...pointed }, path),
        range: rangeWith(item, side, first),
        pointed,
      });
      setRendered(page);
      setNoteView(closed ? false : undefined);
      uncover(performance.now());
    });
    return true;
  }
  function goRange(item: Item, range: ItemRange) {
    if (range.gone) return go(item);
    const page =
      current()?.id === item.id ? stayRendered() : startRendered(true);
    batch(() => {
      const path = onScreen(item) ? item.target.path : undefined;
      go(item, true, atRange(displayed(item, range), path));
      setRendered(page);
    });
  }
  // The entry that a file is on the list with: the one it is open at, or the first
  // one not checked off.
  function entryOf(path: string) {
    const all = items().filter(
      (item) =>
        item.target.path === path && !item.target.missing && onScreen(item),
    );
    const here = all.find((i) => i.id === current()?.id);
    if (here) return here;
    return all.find((i) => !checked(ticks().checks, i)) ?? all[0];
  }
  // A file that a person opens by its name, unlike a jump through the code.
  function file(path: string) {
    const listed = entryOf(path);
    if (listed && !newer()) return go(listed);
    const item = selectedItem();
    const reading = item && { id: item.id, target: item.target };
    const next = listed
      ? { ...itemPlace(newest(), listed), itemJump: true }
      : { ...newest(), target: { path }, reading };
    if (!newer()) return move(next);
    dismissSidebar();
    open(next);
  }
  // The name that a file of the last commit has in the working tree. A
  // comparison opens it under that name by itself.
  async function newName(old: string) {
    const here = place();
    if (!here || compared() || !git() || !payload()?.head.live) return;
    const { exploration_id } = await capture({
      from: snapshot(),
      compare: "HEAD",
    });
    const { files } = await request<{ files: FileInfo[] }>("file_tree", {
      exploration_id,
      include: `^${old.replace(/[\\^$.*+?()[\]{}|]/g, "\\$&")}$`,
    });
    const file = files.find((f) => f.previous === old);
    if (!file) return;
    const { path } = file;
    const next = { ...here, target: { path }, pointed: undefined };
    return { path, open: () => move(next) };
  }
  // Without a value, these turn it on or off.
  function showSplit(on?: boolean) {
    setLayout(on !== undefined, (now) => ({
      newOnly: false,
      split: on ?? !splits(now),
    }));
  }
  function showNew(on?: boolean) {
    setLayout(on !== undefined, (now) => ({
      newOnly: on ?? !(now.newOnly && !now.baseVisit),
      baseVisit: false,
    }));
  }
  function showChanges(on?: boolean) {
    setLayout(on !== undefined, (now) => ({ changes: on ?? !now.changes }));
  }
  // Also while the code is drawn again and is about to take it.
  const focusInCode = () =>
    document.activeElement?.id === "source" ||
    (focusNext && document.activeElement === document.body);
  function preserve(
    action: () => void,
    focused = focusInCode(),
    at?: Pick<Place, "position" | "scrolled">,
  ) {
    const here = place();
    if (!here) return;
    batch(() => {
      const kept = readerRange();
      const was = showing();
      action();
      const next = { ...state(here), kept, ...at };
      update(next);
      if (showing() === was) return;
      focusNext = focused;
      drawn = !hasRows(next);
      setPlace(next);
    });
  }
  // The last switch between document and source, or whole file and changes, with the
  // place before it and what was in view after it.
  interface Turned {
    kind: "document" | "changes";
    to?: Place;
    from: Pick<Place, "position" | "scrolled">;
    landed?: Position;
  }
  let turned: Turned | undefined;
  function inView(): Position | undefined {
    const doc = display()?.document;
    const seen = doc?.seen();
    if (!doc) return viewer()?.position();
    return seen && { ...seen, side: doc.side, passive: true };
  }
  // Without a move in between, the switch back ends exactly where the first began.
  function stayed(kind: Turned["kind"], then: Position, now = inView()) {
    if (!now) return false;
    // Rows above the first one can have come since.
    const row = now.seen?.find(
      ([head, base]) => (then.side === "head" ? head : base) === then.line,
    );
    const offset = then.line === now.line ? now.offset : row?.[2];
    if (Math.abs((offset ?? Infinity) - (then.offset ?? 0)) >= 2) return false;
    const same = (of: "active" | "pressed") =>
      then[of]?.line === now[of]?.line && then[of]?.side === now[of]?.side;
    // The document keeps a line in view that the keys went to.
    if (kind === "document") return now.passive || same("active");
    // The cursor follows the pointer, also on its way to a button. One that rests on
    // another line of the code is there on purpose.
    const points = now.passive && document.querySelector("#source:hover");
    return same("pressed") && (!points || same("active"));
  }
  function turn(kind: Turned["kind"], change: () => void, focused?: boolean) {
    const here = place();
    if (!here) return;
    const { position, scrolled } = state(here);
    const last = turned?.kind === kind && turned.to === here && turned;
    const back = last && (!last.landed || stayed(kind, last.landed));
    const doc = kind === "document" ? display()?.document : undefined;
    // An item stays at its own lines until the reader has moved away from them.
    const own = !position && doc?.first && doc.shows(doc.first);
    const seen = doc && !own && inView();
    preserve(
      change,
      focused,
      back ? last.from : seen ? { position: seen } : undefined,
    );
    const to = place();
    if (to === here) return;
    const mine: Turned = { kind, to, from: { position, scrolled } };
    turned = mine;
    afterLanding = () => {
      mine.landed = inView();
    };
  }
  // The file opens again, at the same place, only when this changes.
  const showing = () => JSON.stringify([input(), wrap(), rendered()]);
  // Open the runs, or fold them if they are all open. A click made before
  // the last one is answered adds to it, and one answer then shows both.
  let expanding: { file: ReturnType<typeof opened>; open: Opened } | undefined;
  async function expandRemoved(
    kind: Kind,
    keys: Interval[],
    place?: (next: Rows) => Promise<Position | undefined>,
    show?: boolean,
  ) {
    const from = input();
    if (!from) return;
    const file = opened();
    const [last, setOpen] = file;
    const base = source()?.before?.id;
    const before = expanding?.file === file ? expanding.open : last();
    // The runs of another old file have other lines.
    const known = before.base === base ? before : none;
    const runs = known[kind];
    // A change can have split a run. Its other part stays as it is.
    const others = keys.reduce<Interval[]>(
      (runs, [first, last]) =>
        runs.flatMap(([a, b]) =>
          [
            [a, Math.min(b, first - 1)] as Interval,
            [Math.max(a, last + 1), b] as Interval,
          ].filter(([a, b]) => a <= b),
        ),
      runs,
    );
    const opens =
      show ?? keys.some((key) => !runs.some((run) => overlaps(run, key)));
    const open = {
      ...known,
      base,
      [kind]: opens ? [...others, ...keys] : others,
    };
    const mine = { file, open };
    expanding = mine;
    const current = () => expanding === mine && opened() === file;
    try {
      const next = openRows({
        ...from,
        expanded: used(open, from),
      });
      await next.ready;
      const position = await place?.(next);
      if (!current()) return;
      // Another layout can have replaced the code the place was taken from.
      if (input() === from)
        preserve(() => setOpen(open), true, position && { position });
      else preserve(() => setOpen(open));
    } catch (e) {
      if (current()) fail(e);
    } finally {
      if (expanding === mine) expanding = undefined;
    }
  }
  // Whether newly opened content takes the keyboard.
  function takeFocus() {
    const now = document.activeElement;
    // Another control that got the focus meanwhile keeps it.
    const moved =
      now !== document.body && now !== focusFrom && focusFrom?.isConnected;
    const take =
      focusNext &&
      !(moved && !now?.classList.contains("code")) &&
      !comments.visible() &&
      !panel() &&
      !launcher() &&
      !now?.matches("input,textarea");
    if (take) focusNext = false;
    return take;
  }
  // `seek` goes to what differs, instead of keeping the place.
  function comparison(base_revision?: number | null, seek = false) {
    const { review_id, revision } = snapshot();
    const submitted = { review_id, revision, base_revision };
    // Only the way back to the whole review resets both sides. Copy an earlier
    // head as the base of the current exploration without resolving its head again.
    if (shot() && base_revision !== undefined)
      choose(
        base_revision === null ? { compare: null } : { restore: submitted },
        seek,
      );
    else changeSnapshot({ ...submitted, seek });
  }
  // Whether nobody has opened the newest revision, which is on its way here with
  // something to read about it.
  const unopened = (data: View) =>
    data.entry?.opened === false &&
    data.revision.revision === data.entry.review.latest_revision &&
    explains(data);
  // The place under a summary that opened by itself comes before any other one, and is
  // not checked off unseen.
  function leavesSummary() {
    if (summary() !== "first") return false;
    setSummary(false);
    focusReader();
    return true;
  }
  let interrupted: { seq: number; id: number; failures: number } | undefined;
  // "shown" is another comparison of the revision on screen, which events keep
  // current.
  type Opening = "restore" | "startup" | "shown";
  // With `newer`, a place of an older version, whose entry can have moved.
  // With `revised`, an item only says where to go on in another revision.
  type Route = Partial<Place> & { newer?: boolean; revised?: boolean };
  function open(route: Route, mode?: Opening) {
    drop(mode === "restore" || route.review_id !== review()?.id);
    // A person who goes to a place sees its line, whatever Find covers since.
    if (route.position)
      route = { ...route, position: { ...route.position, findBar: undefined } };
    return load(route, mode);
  }
  async function load(
    route: Route & { seek?: boolean },
    mode?: Opening | "replace" | { show: number },
    late?: Promise<void>,
  ) {
    const restore = mode === "restore";
    const startup = mode === "startup";
    if (restore || startup) route = sound(route);
    let leads = !route.revised && !!(route.item || route.target);
    const replace = restore || startup || mode === "replace";
    const seq = typeof mode === "object" ? mode.show : undefined;
    const retry = interrupted?.seq === seq ? interrupted : undefined;
    // A file choice during reconnect cancels only the interrupted command.
    if (retry && retry.id !== navigation) return;
    follow.close();
    // A newer version that comes by itself is no place that the reader goes to.
    if (mode !== "replace") reads();
    // What came after the first delivery still does.
    const { id, asked } = retry
      ? goOn({ asked: loading?.asked }, begin)
      : begin();
    // Before registration there is no show for the event stream to replay.
    // Retry only the failed read, keeping the same navigation and snapshot.
    async function read<T>(load: () => Promise<T>): Promise<T> {
      for (let attempt = 0; ; attempt++) {
        try {
          return await load();
        } catch (error) {
          if (
            !startup ||
            !transient(error) ||
            attempt >= 3 ||
            navigation !== id
          )
            throw error;
          await new Promise((resolve) =>
            setTimeout(resolve, 250 * 2 ** attempt),
          );
          if (navigation !== id) throw error;
        }
      }
    }
    try {
      if (startup && session.requested) {
        const start = await read(() =>
          request<{ snapshot: Comparison; leads: boolean }>("viewer_start", {
            view: session.view,
          }),
        );
        if (navigation !== id) return;
        route = start.snapshot;
        leads = start.leads;
      }
      if (!route.review_id && !route.exploration_id) {
        setLauncher(true);
        landed();
        return;
      }
      let observed = refreshId;
      const shown = mode === "shown" ? view() : undefined;
      const list = route.list ?? listId();
      let { view: data, shot: exploration } = shown
        ? { view: shown, shot: undefined }
        : await read(() => loadView(route, list));
      await late;
      if (navigation !== id) return;
      if (late && route.position)
        route.position = { baseId: "", ...route.position };
      if (late) route.position = viewer()?.position() ?? route.position;
      const git = exploration?.git !== false;
      let layoutSetting = git ? undefined : "unified";
      let markdownSetting = openMarkdown;
      const repo = data.entry?.review.scope ?? exploration?.repo;
      const another = review()?.id !== route.review_id;
      if (repo && (another || repo !== scope())) {
        layoutSetting = "unified";
        markdownSetting = "rendered";
        try {
          const keys = ["viewer.default_layout", "viewer.markdown"];
          for (const s of await readSettings(keys, git ? repo : undefined))
            if (s.key === "viewer.markdown") markdownSetting = String(s.value);
            else if (git) layoutSetting = String(s.value);
        } catch (error) {
          fail(error);
        }
        if (navigation !== id) return;
      }
      await started;
      if (navigation !== id) return;
      const snapshot: Comparison = {
        review_id: route.review_id,
        revision: route.review_id ? data.revision.revision : undefined,
        base_revision: route.base_revision,
        exploration_id: route.exploration_id,
      };
      const here = place();
      const enteringReview =
        !restore &&
        route.review_id &&
        !review() &&
        here &&
        scope() === data.entry?.review.scope;
      let keepFile: Place | undefined;
      if (
        enteringReview &&
        !launcher() &&
        !route.item &&
        !route.target &&
        here.target
      ) {
        const target = { path: here.target.path };
        try {
          await openRows(
            query(snapshot, target, { layout: "unified", changes_only: false }),
          ).ready;
          keepFile = {
            ...snapshot,
            target,
            position: viewer()?.position() ?? here.position,
          };
        } catch {
          /* A file unique to the working tree has no review location. */
        }
        if (navigation !== id) return;
      }
      // An event received during any of those requests refreshed the old view.
      // Keep the selected revision and include any newer notices and list edits.
      while (observed !== refreshId) {
        observed = refreshId;
        ({ view: data, shot: exploration } = await read(() =>
          loadView(snapshot, list),
        ));
        if (navigation !== id) return;
      }
      const revision = data.revision;
      let change = route.position ? undefined : route.change;
      if (route.seek && route.target) {
        const { path } = route.target;
        const { files, first } = await changedAround(snapshot, path);
        if (navigation !== id) return;
        const to = files.some((f) => f.path === path || f.previous === path)
          ? path
          : first?.changed && first.path;
        const item = revision.items.find((i) => i.target.path === to);
        const reading = item && { id: item.id, target: item.target };
        if (to) {
          route = { target: { path: to }, reading };
          change = "first";
        }
      }
      const target = route.item
        ? revision.items.find((i) => i.id === route.item)
        : (revision.items.find((item) => !checked(data.checks, item)) ??
          revision.items[0]);
      // Take up a partly read item at its first unticked range.
      const parts =
        target && !route.item
          ? itemRanges(target, data.checks, data.partial)
          : [];
      const resume =
        parts.some((r) => r.read) && parts.find((r) => !(r.read || r.gone));
      // In a repository the lines of the open entry can have moved with the version.
      const entry = route.item ?? route.reading?.id;
      const moved =
        !route.review_id && entry && (route.newer || selectedId() === entry)
          ? revision.items.find((i) => i.id === entry)?.target
          : undefined;
      const range = (at: Place["range"]) => {
        const side = at?.side === "base" ? "base_lines" : "lines";
        if (!at || !moved || !route.target?.[side]) return at;
        const index = route.target[side].findIndex(
          ([first, last]) => first === at.first && last === at.last,
        );
        const before = side === "lines" ? 0 : (moved.lines?.length ?? 0);
        const lines = moved[side]?.[index];
        // One that is gone stays the reader's, so that no other takes its place.
        if (!lines || moved.gone?.includes(before + index)) return at;
        return { ...at, first: lines[0], last: lines[1] };
      };
      const reading = moved
        ? route.reading && { id: route.reading.id, target: moved }
        : route.reading;
      // The file stays open without lines that are gone.
      const lost =
        !!route.item &&
        !!moved?.missing &&
        !!route.target &&
        !route.target.missing;
      const initial =
        (lost && { path: route.target?.path ?? "" }) ||
        (route.item && !route.target?.checked && moved) ||
        route.target ||
        (!route.review_id && !(route.item && target)
          ? exploration?.target
          : undefined);
      const next: Place =
        keepFile ??
        (initial
          ? {
              ...snapshot,
              target: initial,
              change,
              item: lost ? undefined : route.item,
              itemJump: route.itemJump,
              range: lost ? undefined : range(route.range),
              kept: lost ? undefined : range(route.kept),
              position: route.position,
              reading:
                lost && moved && entry ? { id: entry, target: moved } : reading,
              badge: route.badge,
              changes: route.changes,
              split: route.split,
              newOnly: route.newOnly,
              baseVisit: route.baseVisit,
              rendered: route.rendered,
              scrolled: route.scrolled,
              opened: route.opened,
              match: route.match,
            }
          : target
            ? {
                ...itemPlace(snapshot, target),
                ...(resume && {
                  ...atRange(displayed(target, resume)),
                  split: undefined,
                }),
              }
            : snapshot);
      next.list = exploration?.list_id;
      if (next.list && !route.review_id)
        localStorage.setItem(lastList(exploration?.repo), next.list);
      if (enteringReview)
        setReturnTo({
          ...here,
          position: viewer()?.position() ?? here.position,
        });
      else if (!route.review_id || scope() !== data.entry?.review.scope)
        setReturnTo();
      if (route.item && !target)
        notify("This item is no longer on the reading list.");
      if (!restore && !replace) save();
      if (restore) {
        returned(next);
        locations.returned(next);
      } else if (replace && !startup) update(next);
      else remember(next, startup);
      if (openSince.side <= asked) dismissSidebar();
      focusNext = !place() || !replace || restore || focusInCode();
      drawn = !hasRows(next);
      batch(() => {
        if (layoutSetting) {
          setNewOnly(layoutSetting.startsWith("new"));
          setSplit(layoutSetting.startsWith("split"));
          setChanges(layoutSetting.endsWith("changes_only"));
        }
        show(next);
        setShot(exploration);
        setPending();
        setWatchError("");
        setView(data);
        openMarkdown = markdownSetting;
        setRendered(
          next.rendered ??
            startRendered(
              !!(initial?.lines || initial?.base_lines || next.range),
            ),
        );
        nextNote(next);
        setReady(false);
        if (seq === undefined) session.navigate(next);
        arrive(next);
        const opens = behaviour("viewer.open_summary");
        const always = opens === "always" && another;
        const first =
          opens === "first" &&
          !leads &&
          // An agent chose it, or the page goes on to a newer version by itself.
          typeof mode !== "object" &&
          mode !== "replace" &&
          unopened(data as View);
        uncover(
          asked,
          !!route.review_id &&
            !restore &&
            openSince.panel <= asked &&
            (always || (first && "first")),
        );
      });
      if (completed(data.entry)) void afterAnswer();
      // Opening the newest revision answers its notice. Other windows hear of it.
      if (
        route.review_id &&
        revision.revision === data.entry?.review.latest_revision
      )
        setMessages((messages) =>
          messages.filter(
            (m) => ![m.review, m.opens].includes(route.review_id),
          ),
        );
      landed();
      document.title = `${revision.title} · Review Master`;
      // A show can open a review directly on a custom comparison.
      if (route.review_id && (!here || !route.exploration_id))
        request("opened", {
          review_id: route.review_id,
          revision: revision.revision,
          // Then nobody chose it.
          agent: startup && !!session.requested,
        }).catch(fail);
    } catch (error) {
      if (navigation === id) {
        // Leave the show unacknowledged. The event stream backs off and
        // redelivers it. Bound attempts if only this load keeps failing.
        const failures = (retry?.failures ?? 0) + 1;
        if (seq !== undefined && failures <= 3 && transient(error)) {
          interrupted = { seq, id, failures };
          throw error;
        }
        if (startup && session.requested) session.abandon();
        if (!view()) setLauncher(true);
        failed(id, error);
      }
    }
  }
  // Takes back what was said about the folder before.
  let forget = () => {};
  // The list that was read last in a repository.
  const lastList = (repo = "") => `rvw.list ${repo}`;
  async function explore(repo: string, chosen?: string) {
    const list = chosen ?? localStorage.getItem(lastList(repo)) ?? undefined;
    forget();
    const load = begin();
    try {
      const result = await capture({ repo });
      if (loading !== load) return;
      const before = place();
      await goOn(load, () => open({ ...result, list }));
      const { notice, exploration_id } = result;
      // Another place can have been chosen meanwhile, and then nothing opened.
      if (!notice || place() === before) return;
      if (snapshot().exploration_id !== exploration_id) return;
      const said = { text: notice, passes: true };
      setMessages((messages) => [...messages, said]);
      forget = () =>
        setMessages((messages) => messages.filter((m) => m !== said));
    } catch (e) {
      forget = failed(load.id, e);
    }
  }
  // In another version its line can hold other text.
  const unmarked = (match: Place["match"]) =>
    match?.end === undefined ? match : undefined;
  function changeSnapshot(
    next: Comparison & { seek?: boolean },
    mode?: "replace" | { show: number },
    kept?: ReturnType<Viewer["carried"]>,
  ) {
    const here = place();
    if (!here) return;
    // The checked range belongs to the history entry where it was
    // verified. Carry the viewport, without reusing its coordinates.
    const target = here.target?.checked
      ? { path: source()?.path ?? here.target.path }
      : here.target;
    const position = kept?.position ?? viewer()?.position() ?? here.position;
    let match = search.place();
    if (match && kept) {
      const line = kept.line(match.side as Side, match.line);
      match = line ? { ...match, line } : undefined;
    } else match = unmarked(match);
    const { checked, lines, base_lines } = here.target ?? {};
    // Only the rows say which new line an old one leads to, and where a Reload
    // finds the line again. Without them it is the one of its number.
    const old = position
      ? (rereads && position.same) ||
        ([position.side, position.active?.side].includes("base") &&
          (position.baseId === undefined || !compared()))
      : base_lines?.length;
    const side = checked?.side ?? (lines?.length ? undefined : "base");
    const line = side && (side === "base" ? base_lines : lines)?.[0]?.[0];
    const shown = line ? { side, line, baseId: "" } : undefined;
    rereads = mode === "replace";
    return load(
      {
        ...next,
        item: here.item,
        reading: here.reading,
        range: here.range,
        kept: here.kept,
        baseVisit: baseVisit(),
        scrolled: scrolled(here),
        match,
        target,
        position: position ?? shown,
      },
      mode,
      old && !drawn ? drawing() : undefined,
    );
  }
  let lastComparison: Comparison | undefined;
  let lastScope: string | undefined;
  let lastBase: string | undefined;
  function keepComparison(from?: Comparison) {
    lastScope = scope();
    lastComparison = from;
    lastBase = base();
  }
  async function choose(
    selection: {
      at?: string;
      compare?: string | null;
      restore?: Comparison;
    },
    seek = false,
  ) {
    follow.close();
    const from = snapshot();
    const load = begin();
    try {
      const result = await capture({ from, ...selection });
      if (loading !== load) return;
      keepComparison(
        selection.compare === null && compared() ? from : undefined,
      );
      goOn(load, () =>
        changeSnapshot({
          review_id: from.review_id,
          revision: from.revision,
          exploration_id: result.exploration_id,
          base_revision: selection.at
            ? (from.base_revision ?? undefined)
            : selection.restore?.base_revision,
          seek,
        }),
      );
    } catch (e) {
      failed(load.id, e);
    }
  }
  const submittedBase = (): Named => ({
    name: rev()?.payload.base?.requested,
    run: () => comparison(),
  });
  const earlier = (n: number, seek = false): Named => ({
    name: `Revision ${n}`,
    run: () => comparison(n, seek),
  });
  // The comparison that `d` turns on.
  function nextComparison(): Named {
    const last = lastComparison;
    if (
      last &&
      lastScope === scope() &&
      last.review_id === snapshot().review_id &&
      last.revision === snapshot().revision
    )
      return {
        name: lastBase,
        run: () => {
          if (shot() || last.exploration_id) choose({ restore: last });
          else changeSnapshot(last);
        },
      };
    if (review() && !shot() && rev()?.payload.base) return submittedBase();
    if (review() && !shot() && num() > 1) return earlier(num() - 1);
    return { name: "HEAD", run: () => choose({ compare: "HEAD" }) };
  }
  function swapComparison() {
    press({
      kind: "comparison",
      look: ({ on }) =>
        on
          ? { on: false, against: undefined }
          : { on: true, against: base() ?? nextComparison().name },
      run: () => {
        if (!compared()) return nextComparison().run();
        keepComparison(snapshot());
        comparison(null);
      },
    });
  }
  createEffect(() => {
    const from = snapshot();
    const current = shot();
    const watching = path();
    // It was said of the file that was open before.
    setPending();
    const first = starts();
    if (!current || !(live() || first)) return;
    let stopped = false,
      running = false;
    // While Changed on disk waits, only what brings these lines back can change the
    // screen. So the page looks less and less often, and at once when nothing that a
    // person has open or marked holds it any more, or when they rest at other lines.
    const refresh = behaviour("viewer.refresh_ms");
    const every = first ? Math.min(250, refresh) : refresh;
    const asks = behaviour("viewer.changed_file") === "ask";
    let pause = every;
    let again = 0;
    // Each look at a very large repository keeps a processor busy for a while, so the page
    // rests for four times as long. In any other one it never does, however slow the
    // machine is at the moment.
    let large = first;
    let rested = 0;
    let rests: ReturnType<typeof setTimeout> | undefined;
    let held = false;
    // The lines on screen at the last look, and a moment ago.
    let looked = "";
    let passing = "";
    function waits(exploration_id: string, holds: boolean) {
      setPending(exploration_id);
      held = holds;
      pause = Math.min(2 * pause, Math.max(60_000, every));
      again = performance.now() + pause;
    }
    // A list, a jump that waits for the index, a card and marked text would
    // go with the next version, which can come every few seconds. A pointer can
    // rest on a name for hours, and text can stay marked, so those two hold it up
    // for a minute. When the open file changed they wait for Reload, as marked ranges
    // do, which have the line numbers of this version.
    function reads(changed: boolean) {
      if (follow.waits() || locations.pins().length) return true;
      const { lines, base_lines } = input() ?? {};
      if (changed && (lines?.length || base_lines?.length || viewer()?.marks()))
        return true;
      if (!changed && Date.now() - (newer()?.since ?? 0) > 60_000) return false;
      const marked = viewer()?.marked() ?? second.viewer()?.marked();
      return (
        !!document.querySelector(".signature") ||
        // Not the text that is selected in a field.
        (marked ? !marked.clicked : !(getSelection()?.isCollapsed ?? true))
      );
    }
    async function look() {
      if (running) return;
      const away =
        document.hidden || comments.visible() || launcher() || !!panel();
      if (away && !(first && !newer())) return;
      if (performance.now() < rested) return;
      const lines = String(viewer()?.seen());
      const stands = lines !== looked && lines === passing;
      passing = lines;
      if (
        pending() &&
        performance.now() < again &&
        (held ? reads(true) : !stands)
      )
        return;
      looked = lines;
      running = true;
      const start = performance.now();
      try {
        const id = navigation;
        const seen = viewer()?.seen();
        const result = await capture({ from, refresh: true, watching, seen });
        large = !!result.large;
        if (stopped || id !== navigation || busy()) return;
        if (result.unchanged) {
          setWatchError("");
          setPending();
          setFound();
          pause = every;
          return;
        }
        setWatchError("");
        const { exploration_id, changed = false } = result;
        if (first) {
          // All files are there, also for who has a comment or a list open.
          if (!newer())
            setFound({ from, exploration_id, since: Date.now(), stays: false });
          goesTo();
          if (comments.visible() || launcher() || panel() || linking) return;
        }
        if (comments.visible()) waits(exploration_id, true);
        else {
          const since = newer()?.since;
          // A pointer that passes a name does not bring the notice.
          const stays = since !== undefined && !first;
          setFound({ from, exploration_id, since: since ?? Date.now(), stays });
          const holds = reads(changed);
          if (changed && (holds || (asks && !result.seen_at)))
            return waits(exploration_id, holds);
          if (!changed) {
            setPending();
            pause = every;
          }
          if (holds) return;
          const next = { ...from, exploration_id };
          // First, or the rows ask for an index that starts from nothing.
          await goesOn(from, next);
          const rows = await readAhead(next, result.seen_at);
          const kept =
            rows && seen && result.seen_at
              ? viewer()?.carried(rows, seen, result.seen_at)
              : undefined;
          // Scrolled meanwhile, it only looks again.
          const same = String(viewer()?.seen()) === String(seen);
          const lost = asks && changed && !kept;
          if (lost && same && !stopped && id === navigation)
            waits(exploration_id, false);
          if (
            lost ||
            stopped ||
            id !== navigation ||
            busy() ||
            comments.visible() ||
            launcher() ||
            panel() ||
            reads(changed)
          )
            await goesOn(next, from);
          // Nobody asked for it, so it closes nothing.
          else goOn({ asked: 0 }, () => changeSnapshot(next, "replace", kept));
        }
      } catch (e) {
        if (!stopped) setWatchError(String(e));
      } finally {
        const rest = Math.min(4 * (performance.now() - start), 60_000);
        if (large && !(first && newer())) {
          rested = performance.now() + rest;
          clearTimeout(rests);
          if (!stopped) rests = setTimeout(look, rest);
        }
        running = false;
      }
    }
    // Who comes back to the window sees at once what changed meanwhile.
    const back = () => {
      if (!rested || document.hidden) return;
      rested = 0;
      void look();
    };
    const timer = setInterval(look, every);
    if (first) untrack(() => void look());
    window.addEventListener("focus", back);
    document.addEventListener("visibilitychange", back);
    onCleanup(() => {
      stopped = true;
      clearInterval(timer);
      clearTimeout(rests);
      window.removeEventListener("focus", back);
      document.removeEventListener("visibilitychange", back);
    });
  });
  // The navigation that a Reload under way belongs to.
  const [reloading, setReloading] = createSignal<number>();
  // What was found when the button came can be old by now, or a file that was
  // only half written. Look again, which takes seconds in a large repository.
  const reloads = () => reloading() !== undefined || awaits("reload");
  async function reload() {
    if (reloads() && !acting) return;
    // Back and Forward show their place first.
    if (loading && !isCurrent()) {
      const run = () => payload()?.head.live && void reload();
      return press({ kind: "reload", run });
    }
    const from = snapshot();
    const load = begin();
    load.looks = true;
    let mine = load.id;
    setReloading(mine);
    // A comment that is open closes now, and keeps its draft.
    comments.close(false);
    try {
      const { unchanged, exploration_id } = await capture({
        from,
        refresh: true,
      });
      if (loading !== load) return;
      if (unchanged) {
        setPending();
        setFound();
        landed();
        return;
      }
      const opening = goOn(load, () =>
        changeSnapshot({ ...from, exploration_id }, "replace"),
      );
      mine = navigation;
      setReloading(mine);
      await opening;
    } catch (e) {
      failed(load.id, e);
    } finally {
      // It can have been stopped and another one started.
      if (reloading() === mine) setReloading();
    }
  }
  const ReloadButton = () => (
    <button
      type="button"
      class="link"
      aria-disabled={reloads()}
      onClick={reload}
    >
      {reloads() ? "Reloading…" : "Reload"}
    </button>
  );
  // What a person opens meanwhile would close when the new code comes, and the
  // rest of their typing would run as keys. It stops the Reload, and the button
  // stays. What still waits for the Reload would do the same, so it goes too,
  // except for a layout, which closes only a comment.
  //
  // An answer, a comment and a new entry of the list are for the revision on
  // screen, so they stop any load that would bring another one.
  createEffect(
    on(
      () => [
        comments.visible(),
        panel() === "respond" || panel() === "add",
        !!panel(),
        launcher(),
        session.open(),
        summary(),
        !!indexes(),
      ],
      (now, before) => {
        const since = now.map((open, i) => open && !before?.[i]);
        const writes = loading && (since[0] || since[1]);
        if (writes || (reloading() !== undefined && since.includes(true))) {
          // A new version that comes by itself is not missed.
          if (writes && loading?.asked)
            toast("Stopped opening another page, to keep this one.");
          // The browser has not gone to the other entry yet.
          refused = !!loading?.travels && isCurrent();
          drop(comments.visible());
          moveOn();
          // Back had already gone to the entry of the other place.
          const here = place();
          if (here && !isCurrent() && !comeBack()) remember(state(here));
        }
      },
    ),
  );
  function visit(
    at: Comparison,
    location: Location,
    from?: Place,
    item?: Item,
  ) {
    second.toMain();
    const { target, column = 1, lastColumn, badge } = location;
    const side = target.base_lines ? "base" : "head";
    const line = (target.base_lines ?? target.lines)?.[0]?.[0] ?? 1;
    const here = place(),
      v = viewer(),
      page = v?.rows.page;
    const same = JSON.stringify(at) === JSON.stringify(snapshot());
    const offset = same ? stays(target.path, side, line) : undefined;
    const position = {
      side,
      line,
      active: { side, line, column, lastColumn, offset },
    } as const;
    const next: Place = {
      ...at,
      item: item?.id,
      target: item?.target ?? target,
      kept: item && rangeWith(item, side, line),
      // The entry does not say which side the comment is on.
      baseVisit: item && side === "base",
      position,
      split: split(),
      newOnly: newOnly(),
      changes: false,
      badge: badge && [badge, side, `line ${line}`].join(" · "),
      match: location.match && { side, line, column, end: lastColumn },
      rendered: false,
    };
    if (!same) {
      open(next);
      return;
    }
    if (
      badge &&
      here &&
      v &&
      page &&
      target.path ===
        (side === "base" ? (page.previous ?? page.path) : page.path)
    ) {
      const row = v.rows.loaded(side, line);
      if (row !== undefined) {
        moveOn();
        follow.close();
        save(from);
        search.leave();
        session.leave();
        // The first arrival banner takes height from the code viewport.
        // Scroll against the space the destination will actually have.
        setArrival(next);
        v.jump(row, side, column, lastColumn);
        remember(state(here));
        return;
      }
    }
    batch(() => {
      move(next, false, from);
      setRendered(false);
    });
  }
  const locations = locationLists(checkedId, visit);
  const follow = followCode(
    snapshot,
    viewer,
    locations,
    second,
    originFor,
    visit,
    (side) => payload()?.[side]?.omitted ?? [],
    (name) => search.all(name),
    fail,
  );
  createEffect(
    on(snapshot, (at) => {
      const list = locations.list();
      if (list?.origin && JSON.stringify(list.snapshot) !== JSON.stringify(at))
        locations.show();
    }),
  );
  // Several places that an agent names come as a list, and lie under no summary either.
  createEffect(() => {
    if (locations.list() && untrack(summary) === "first") setSummary(false);
  });
  const search = searchTools(
    snapshot,
    newest,
    path,
    viewer,
    compared,
    showingNew,
    locations,
    follow,
    second.aimed,
    // Find reads the source, and all of it.
    () => {
      const doc = display()?.document;
      const at = doc?.scrolled();
      const file = path();
      const before = { rendered: rendered(), changes: changes() };
      const position: Position | undefined = doc &&
        at && { side: doc.side, line: at.line, offset: 0, passive: true };
      preserve(
        () => {
          if (doc || !display()) setRendered(false);
          setChanges(false);
        },
        false,
        position && { position },
      );
      if (!doc) return;
      // Near its end the source cannot stand at the line of the document. Lines
      // that wrap get their heights, and the source its place, in a frame.
      const top = () => document.querySelector(".code")?.scrollTop ?? 0;
      let stood: number | undefined;
      const stand = () => {
        stood = top();
      };
      afterLanding = () => {
        stand();
        requestAnimationFrame(() => requestAnimationFrame(stand));
      };
      return () => {
        if (path() !== file || rendered() !== false) return;
        // Whoever read on in the source goes on from there. A line or two is
        // not reading on, and nor is scrolling down to a line further up.
        const now = viewer()?.position();
        const moved = top() - (stood ?? top());
        const stayed =
          !now ||
          !at ||
          Math.abs(now.line - at.line) < 2 ||
          Math.abs(moved) < 40 ||
          (moved > 0 && now.line < at.line);
        return () =>
          preserve(
            () => {
              setRendered(before.rendered);
              setChanges(before.changes);
            },
            true,
            stayed ? { scrolled: at } : undefined,
          );
      };
    },
    fail,
  );
  // The card of the note would cover these.
  for (const opens of [second.shown, search.open])
    createEffect(
      on(
        () => !!opens(),
        (open) => open && setNoteView(false),
      ),
    );
  const session = agents(
    snapshot,
    scope,
    path,
    () => {
      const item = current();
      const sides = (["head", "base"] as const).filter(
        (side) => item && onScreen(item, side),
      );
      return item && { ...item, sides, list: listId() };
    },
    viewer,
    source,
    explorer,
    locations,
    search.stop,
    async (action, target) => {
      const { snapshot: shot, seq, compare, opening, item, keeps } = action;
      const list = action.list ?? undefined;
      const running = loading?.key;
      // Whether the person chose something that is still on its way.
      const chose = !!loading && !loading.looks;
      // It points into an entry that they have left since the agent asked.
      if (keeps && (chose || current()?.id !== keeps || list !== listId()))
        return false;
      // Keys come after the comparison that the window opened with, and after
      // a show that is sent again.
      if (
        (compare || target?.base_lines) &&
        !opening &&
        interrupted?.seq !== seq
      )
        drop();
      if (item) {
        await load({ ...shot, list, item, itemJump: true }, { show: seq });
        return selectedId() === item && (!list || listId() === list);
      }
      if (target) {
        if (!chose && same(shot, snapshot()) && pointAt(target)) return true;
        setChanges(false);
        await load({ ...shot, target }, { show: seq });
        // A reader can cancel the jump without leaving the snapshot or even the file.
        return checkedId() === target.checked?.id;
      }
      if (running || !same(shot, snapshot())) {
        keepComparison(compared() ? snapshot() : undefined);
        await changeSnapshot(shot, { show: seq });
      }
      return true;
    },
    fail,
    focusReader,
    // What a person writes in these belongs to the code on screen.
    () =>
      comments.writing() ||
      panel() === "respond" ||
      panel() === "add" ||
      typing(),
    (shows, text, run, dismissed) =>
      setMessages((messages) => [
        ...messages.filter((m) => m.shows !== shows),
        ...(text
          ? [
              {
                text,
                shows,
                action: "Show",
                run: () => {
                  comments.close(false);
                  closeLauncher();
                  run?.();
                },
                dismissed,
              },
            ]
          : []),
      ]),
  );
  const marks = () => [...comments.marks(), ...session.marks()];
  createEffect(() => viewer()?.markers(marks()));
  createEffect(() => second.viewer()?.markers(comments.secondMarks()));
  const oldComments = () => {
    const old = marks().filter((mark) => mark.side === "base");
    return old.length ? howMany(old) : "";
  };
  function switchTo(n: number) {
    const item = place()?.item;
    open({ review_id: review()?.id, revision: n, item, revised: true });
    setAsked(n);
  }
  const ranges = () => (current() ? (display()?.ranges ?? []) : []);
  function rangeLabel() {
    const { current: chosen, hidden, gone } = display() ?? {};
    // An item that opened with none of its ranges in view is at its first.
    const at = () => (readerRange() ? rangeHere() : ranges()[0]);
    const range = chosen ?? (hidden ? at() : undefined);
    const label = [];
    if (range && current()) {
      const { index, side, first, last } = range;
      const lines = first === last ? `line ${first}` : `lines ${first}–${last}`;
      label.push(`Range ${index + 1} of ${ranges().length} · ${side} ${lines}`);
      if (hidden) label.push("hidden");
    }
    if (current() && gone)
      label.push(
        `${gone} ${gone === 1 ? "range" : "ranges"} no longer in the file`,
      );
    return label.join(" · ");
  }
  // Opening an item selects the first visible requested row, which
  // can be a later range (or none at all) in changes-only mode.
  function openingRange() {
    const { document, opening } = display() ?? {};
    return ranges().find(({ side, first, last }) => {
      if (document) return side === document.side && first === document.first;
      const cell = opening?.[side];
      return cell?.selected && first <= cell.line && cell.line <= last;
    });
  }
  const readerRange = () => place()?.range ?? place()?.kept ?? openingRange();
  // The range that a step to the next one starts from. This snapshot may not
  // have the reader's range. Another is not in its place.
  function rangeHere() {
    const at = readerRange();
    return ranges().find(
      (r) => r.side === at?.side && r.first === at.first && r.last === at.last,
    );
  }
  function stepRange(direction: number) {
    const here = place();
    const list = ranges();
    if (!here || list.length < 2) return;
    const from = rangeHere();
    const previous = from ? list.indexOf(from) : -1;
    const index =
      previous < 0
        ? direction > 0
          ? 0
          : list.length - 1
        : previous + direction;
    const range = list[index];
    if (!range) return;
    const page = stayRendered();
    batch(() => {
      move({ ...here, ...atRange(range, here.target?.path) });
      setRendered(page);
    });
  }
  function nextItem(direction: number, skipRead = false) {
    const list = items();
    const start = list.findIndex((i) => i.id === selectedItem()?.id);
    for (let i = start + direction; i >= 0 && i < list.length; i += direction) {
      const item = list[i];
      if (!(hidden() || skipRead) || !checked(view()?.checks ?? {}, item))
        return item;
    }
  }
  const notRead = () =>
    items().filter((item) => !checked(ticks().checks, item)).length;
  function unticked() {
    const item = current();
    const at = rangeHere();
    if (!item || !at) return;
    const { checks, partial } = ticks();
    const range = itemRanges(item, checks, partial).find(
      (r) => r.side === at.side && r.first === at.first && r.last === at.last,
    );
    return range && !range.read ? { item, range } : undefined;
  }
  // Whether the key that runs now only repeats, because it is held.
  let heldDown = false;
  function step(direction: number) {
    if (leavesSummary()) return;
    const again = !heldDown;
    press({
      kind: "step",
      run: () => {
        if (!items().length)
          return void stepFile(direction, undefined, again && direction > 0);
        const item = nextItem(direction);
        if (item) return go(item);
        const end = `This is the ${direction > 0 ? "last" : "first"} entry`;
        toast(notRead() ? `${end} · ${notRead()} not read` : end);
      },
    });
  }
  // Some of the changed files around the open one, in the order of the explorer.
  // The daemon compares all files again for each request, so one is enough for
  // many steps, and no step needs more than one.
  let part: { at: Comparison; here: string; page: Tree } | undefined;
  let asking: { at: Comparison; here: string; page: Promise<Tree> } | undefined;
  function changedAround(at: Comparison, here: string) {
    if (asking?.here === here && sameSnapshot(asking.at, at))
      return asking.page;
    const page = request<Tree>("file_tree", {
      ...at,
      changed_only: true,
      folders_first: behaviour("explorer.order") === "folders_first",
      around: here,
      // Many files to pass over can lie between two that are not hidden.
      limit: hideMarked() ? 4096 : 1024,
    });
    const mine = { at, here, page };
    asking = mine;
    page
      .then((page) => {
        if (asking === mine) part = { at, here, page };
      })
      .catch(() => {})
      .finally(() => {
        if (asking === mine) asking = undefined;
      });
    return page;
  }
  createEffect(
    on(
      () => behaviour("explorer.order"),
      () => {
        part = undefined;
        asking = undefined;
      },
      { defer: true },
    ),
  );
  // The changed file before or after this one, if this page tells. Without the
  // file it tells nothing, unless it was read for it: the file can have another
  // name elsewhere in the list.
  function besides(
    { files, offset, position, next }: Tree,
    here: string,
    direction: number,
    own: boolean,
  ) {
    let at = files.findIndex((f) => f.path === here);
    if (at < 0) at = files.findIndex((f) => f.previous === here);
    let after = at + 1;
    if (at < 0) {
      if (!own || position === null) return;
      // It has not changed, and the steps start from where it would be.
      at = after = position - offset;
    }
    const to = direction > 0 ? after : at - 1;
    const known = direction > 0 ? next === null : offset === 0;
    if (files[to] || known) return { path: files[to]?.path };
  }
  // Without a list, the changed files are what there is to go through.
  // It passes over those that are hidden because they are marked as read.
  async function nextFile(direction: number, skipRead = false) {
    const at = snapshot();
    const passed =
      hideMarked() || skipRead ? readFiles(at, skipRead).read : new Set();
    let here = path() ?? "";
    while (true) {
      const kept = part && sameSnapshot(part.at, at) ? part : undefined;
      const found =
        (kept && besides(kept.page, here, direction, kept.here === here)) ??
        besides(await changedAround(at, here), here, direction, true);
      if (!found?.path) return;
      here = found.path;
      if (!passed.has(here)) return here;
    }
  }
  // The first changed file that is not marked as read.
  async function firstUnread() {
    const at = snapshot();
    let offset: number | null = 0;
    while (offset !== null) {
      const page: Tree = await request<Tree>("file_tree", {
        ...at,
        changed_only: true,
        folders_first: behaviour("explorer.order") === "folders_first",
        offset,
        limit: 4096,
      });
      const { read } = readFiles(at, true);
      const found = page.files.find((f) => !read.has(f.path));
      if (found) return found.path;
      offset = page.next;
    }
  }
  // The step that found no file after the last one, and said so.
  let ended = Number.NaN;
  // The file that opens when nobody has chosen one.
  function openFirst(path: string, changed: boolean) {
    const change = changed ? "first" : undefined;
    if (!place()?.target)
      move({ ...snapshot(), target: { path }, change }, true);
  }
  async function stepFile(
    direction: number,
    // Set for a step from one change to the next, which the source shows.
    change?: Place["change"],
    // Whether a second step goes on to the first file that is not read.
    round = false,
  ) {
    if (!compared()) return;
    const load = begin();
    const to = (path: string) =>
      batch(() => {
        move({
          ...snapshot(),
          target: { path },
          change: change ?? "first",
        });
        if (change) setRendered(rendered() ?? "automatic");
      });
    try {
      // The explorer has not told yet which file opens first. The step starts there.
      if (!path()) {
        const { first } = await changedAround(snapshot(), "");
        if (loading !== load) return;
        if (first) openFirst(first.path, first.changed);
      }
      const next = await nextFile(direction);
      if (loading !== load) return;
      if (next) goOn(load, () => to(next));
      else {
        const { read, total = 0 } = readFiles(snapshot());
        const here = markable();
        const left = Math.max(0, total - read.size);
        const others = left - (here && !read.has(here) ? 1 : 0);
        // Nothing else was done since that step.
        const first =
          round && others > 0 && ended === load.id - 1
            ? await firstUnread()
            : undefined;
        if (loading !== load) return;
        if (first) {
          goOn(load, () => to(first));
          toast(`${left} not read, from the top`);
        } else {
          const end = direction > 0 ? "last" : "first";
          const text = `This is the ${end} changed file`;
          // Those that are marked can come after it in the explorer.
          const only = hideMarked() ? " not marked as read" : "";
          const count = `${left} ${only ? "in all" : "not read"}`;
          const again =
            others > 0 && direction > 0
              ? tip("", "next_item", " · Press ", " again for the first")
              : "";
          toast(text + only + (left ? ` · ${count}${again}` : ""));
          ended = load.id;
        }
      }
      landed();
    } catch (e) {
      failed(load.id, e);
    }
  }
  // Marks the file and goes on, as the key does in a reading list. Files outside a list
  // are only marked.
  const advances = () =>
    !items().length && behaviour("review.after_check") !== "stay";
  async function markFileOn(file: string) {
    // Nobody has seen a file without rows, or meant one that came just now.
    if (checking || !drawn || performance.now() < rests) return;
    if (isMarked(file) || !advances()) return void toggleMark(file);
    const from = path();
    checking = true;
    try {
      const saved = await toggleMark(file);
      // They can have gone elsewhere meanwhile.
      const { read } = readFiles(snapshot(), true);
      if (saved && !loading && path() === from && read.has(file))
        await nextUnread();
    } finally {
      checking = false;
    }
  }
  async function nextUnread() {
    const load = begin();
    try {
      const below = await nextFile(1, true);
      const to = below ?? (await firstUnread());
      if (loading !== load) return;
      if (to) {
        goOn(load, () =>
          move({ ...snapshot(), target: { path: to }, change: "first" }),
        );
        rest = below ? 400 : 1000;
      } else rests = performance.now() + 400;
      if (to && !below) {
        const { read, total = 0 } = readFiles(snapshot());
        toast(`${total - read.size} left, from the top`);
      }
      landed();
    } catch (e) {
      failed(load.id, e);
    }
  }
  // Check writes go out one after another, in click order. The list shows
  // them at once, so the next click acts on what the reader sees.
  const saving = inTurn();
  const [writes, setWrites] = createSignal<
    { entry: string; read: boolean; range?: ItemRange }[]
  >([]);
  const entryKey = (item: Item) =>
    JSON.stringify([destination(), item.id, item.target]);
  const ticks = createMemo(() => {
    let { checks = {}, partial = {} } = view() ?? {};
    for (const { entry, read, range } of writes()) {
      const item = rev()?.items.find((i) => entryKey(i) === entry);
      if (!item) continue;
      const parts = itemRanges(item, checks, partial);
      const left = parts.filter((r) =>
        r.side === range?.side && r.index === range.index ? read : r.read,
      );
      const { [item.id]: _check, ...others } = checks;
      const { [item.id]: _ticks, ...rest } = partial;
      checks = others;
      partial = rest;
      if (range ? left.length === parts.length : read)
        checks = { ...checks, [item.id]: { at: 0, carried: false } };
      else if (range) partial = { ...partial, [item.id]: left };
    }
    return { checks, partial };
  });
  // Going round to the top is not expected, so a press that follows at once is not
  // for the entry that is there now.
  let round = Number.NEGATIVE_INFINITY;
  const rested = () => performance.now() - round > 1000;
  function tick() {
    if (leavesSummary()) return;
    const item = current();
    const file = !item && markable();
    // A held key neither races through the files nor turns a mark on and off.
    if (file && !heldDown) void markFileOn(file);
    if (item && rested()) check(item, true, true);
    const away = !item && !file && selectedItem();
    if (away)
      toast(
        tip(
          "This is not the marked entry, so nothing was checked off",
          "current_item",
          ". Press ",
          " to go back to it",
        ),
      );
  }
  async function check(
    item: Item,
    read: boolean,
    advance = false,
    range?: ItemRange,
  ) {
    // Holding x waits for each item instead of racing through the list.
    if (advance && checking) return;
    const after = behaviour("review.after_check");
    const onward =
      read &&
      (after === "always_next"
        ? current()?.id === item.id
        : after !== "stay" && advance);
    const open = current()?.id === item.id;
    const old = range ? range.side === "base" : item.target.base_lines?.length;
    // The open entry can be there with the lines of another comparison.
    const other = open && !onScreen(item, range?.side);
    const leftOut = open && !other && !!display()?.leftOut.length;
    // Its lines, or another place, are on their way.
    if (advance && other && loading && !loading.looks) return;
    if (
      read &&
      !item.target.missing &&
      // Old lines can only be read, and checked off, in the source.
      (other ||
        leftOut ||
        (old && (!open || documentMode() || !display()?.oldRanges)))
    ) {
      batch(() => {
        if (range) goRange(item, range);
        else go(item);
        if (leftOut) setRendered(false);
      });
      const lines = old ? "the old lines" : "the lines of this entry";
      toast(`Showing ${lines}. Check again once read.`);
      return;
    }
    const here = place();
    if (advance) checking = true;
    const write = { entry: entryKey(item), read, range };
    setWrites((all) => [...all, write]);
    const to = destination();
    const save = checkItem(
      saving.send,
      to,
      item,
      read,
      range && { side: range.side, index: range.index },
    );
    try {
      await save;
      await refresh();
      // This list has every earlier write too. One whose own refresh is slower
      // must not show over it.
      setWrites((all) => all.slice(all.indexOf(write) + 1));
      if (
        onward &&
        here === place() &&
        current() &&
        checked(ticks().checks, item)
      ) {
        const next = nextItem(1, true);
        const above = items().find((i) => !checked(ticks().checks, i));
        if (next) go(next);
        else if (above) {
          go(above);
          round = performance.now();
          toast(`${notRead()} left, from the top`);
        }
      }
    } catch (e) {
      fail(e);
      await refresh().catch(fail);
    } finally {
      setWrites((all) => all.filter((w) => w !== write));
      if (advance) checking = false;
    }
  }
  const lists = createMemo(() =>
    review() ? [] : inbox().lists.filter(({ repo }) => repo === scope()),
  );
  function removed(repo: string, list: string, title = "", reopens = false) {
    const repeats = `removed ${list}`;
    async function undo() {
      try {
        await request("restore_list", { repo, list_id: list });
        await refresh();
        if (reopens && !review() && !launcher() && scope() === repo)
          await open({ ...snapshot(), list });
      } catch (e) {
        fail(e);
        // The daemon can be back in a moment.
        removed(repo, list, title, reopens);
      }
    }
    const notice = passing({
      text: `Removed ${title}`,
      repeats,
      action: "Undo",
      run: () => void undo(),
    });
    setMessages((all) => [...all.filter((m) => m.repeats !== repeats), notice]);
  }
  async function removeList({ repo, list_id, title }: ListSummary) {
    const shown = list_id === listId();
    try {
      await saving.done();
      await request("remove_list", { repo, list_id });
      await refresh();
      removed(repo, list_id, title, shown);
      // The newest of the others comes in its place.
      if (shown && !review()) await open(snapshot());
    } catch (e) {
      fail(e);
      refresh().catch(fail);
    }
  }
  async function remove(item: Item) {
    try {
      await removeItem(destination(), item);
      await refresh();
    } catch (e) {
      fail(e);
      refresh().catch(fail);
    }
  }
  createEffect(() => {
    const item = nextItem(1);
    if (ready() && item && !item.target.missing) {
      const input = query(snapshot(), item.target, layout());
      const timer = setTimeout(() => openRows(input), 0);
      onCleanup(() => clearTimeout(timer));
    } else if (ready() && compared() && !items().length && !live()) {
      // A working tree has another version every few seconds, so it waits for a step.
      const [at, shown] = [snapshot(), layout()];
      let stopped = false;
      onCleanup(() => {
        stopped = true;
      });
      // A step says what is wrong when it reads them.
      untrack(() => nextFile(1)).then(
        (path) => {
          if (path && !stopped) openRows(query(at, { path }, shown, true));
        },
        () => {},
      );
    }
  });
  createEffect(() => {
    const list = items();
    const at = list.findIndex((i) => i.id === selectedItem()?.id);
    if (!ready()) return;
    const nearby =
      at < 0
        ? []
        : [
            ...list.slice(at + 1, at + 4),
            ...list.slice(Math.max(0, at - 3), at),
          ];
    const data = reviewing();
    const abort = new AbortController();
    onCleanup(() => abort.abort());
    void readNotes(
      nearby
        .filter((i) => !i.note_events)
        .map((i) => i.note)
        .concat(data ? summaryTexts(data) : []),
      abort.signal,
    );
  });
  function reveal(filter = false) {
    setSidebar(true);
    if (filter) explorer()?.filter();
    else explorer()?.reveal();
  }
  function toggleWrap() {
    const change = () => setWrap(!wrap());
    if (place()) preserve(change);
    else change();
    localStorage.setItem("rvw.wrap", String(wrap()));
  }
  function toggleDocument() {
    turn("document", () => setRendered(!documentMode()));
  }
  function commentOnSource() {
    // The source takes the focus over from the document, also after a click.
    focusReader();
    turn("document", () => setRendered(false), true);
    toast(
      tip("Comments are on the source. Press", "comment", " ", " at a line."),
    );
  }
  // A link in a document opens a file of the same snapshot, or goes to a heading.
  // A link that was followed waits for the list of files, and the page for the link.
  let linking = 0;
  async function openLink(to: string) {
    linking++;
    await followLink(to).finally(() => linking--);
  }
  async function followLink(to: string) {
    const doc = display()?.document;
    const from = path();
    if (!doc || !from) return;
    setMessages((items) => items.filter((m) => m.toast !== "failed"));
    const at = linked(from, to);
    if (!at) return toast(`${to} is outside this repository`, "failed");
    const { heading, line } = at;
    if (at.path === from && !line) {
      save();
      if (!doc.to(heading))
        return toast(`No heading “${heading}” in this file`, "failed");
      moveOn();
      session.leave();
      const here = place();
      if (here) remember(state(here));
      return;
    }
    const id = navigation;
    const none = "This file is not in this version";
    const find = async (path: string) => {
      const target: Target = { path, lines: line ? [[line, line]] : undefined };
      const page = await openRows(query(snapshot(), target, layout())).ready;
      // A comparison also has files that are deleted, or have another name now.
      if (doc.side === "head" && (!page.after || page.path !== path))
        throw Error(none);
      return target;
    };
    const missing = (e: Error): undefined => {
      if (e.message !== none) throw e;
    };
    const name = at.path || "This repository";
    let target: Target | undefined;
    let why = `${name} is not in this version`;
    try {
      if (at.path) target = await find(at.path).catch(missing);
      if (!target) {
        const folder = at.path && `${at.path}/`;
        target = await find(`${folder}README.md`).catch(missing);
        if (!target) {
          const inside = await request<{ files: FileInfo[] }>("file_tree", {
            ...snapshot(),
            include: `^${folder.replace(/[\\^$.*+?()[\]{}|]/g, "\\$&")}`,
            limit: 100,
          });
          if (inside.files.some((file) => file.status !== "Deleted"))
            why = `${name} has no README.md`;
        }
      }
    } catch (e) {
      why = `${name}: ${reason(e)}`;
    }
    if (navigation !== id) return;
    if (!target) return toast(why, "failed");
    const found = target;
    batch(() => {
      const page = !line || startRendered(true);
      const reads = markdown(found.path) && page !== false;
      // Its lines can be outside the changes.
      move({
        ...snapshot(),
        target: found,
        heading,
        ...(!reads && { changes: false }),
      });
      if (markdown(found.path)) setRendered(page);
    });
  }
  let copyId = 0;
  function copyLocation(withReference: boolean) {
    const file = path();
    if (!file) return reveal();
    const id = ++copyId;
    let text: Promise<string>;
    if (withReference) {
      const v = second.reading();
      const data = payload();
      const doc = v ? undefined : display()?.document;
      const rows = v?.rows ?? doc?.rows;
      if (!rows || !data) return;
      text = reference(scope(), data, rows, v?.referenceSelection(), doc?.line);
    } else text = Promise.resolve(fullPath(scope(), file));
    writeClipboard(text)
      .then(() => text)
      .then(
        // A reference can carry the source below its first line.
        (value) => id === copyId && toast(`Copied ${value.split("\n", 1)[0]}`),
        (e) =>
          id === copyId && toast(`Could not copy · ${reason(e)}`, "failed"),
      );
  }
  const [editorPath, setEditorPath] = createSignal<string>();
  const [editorReason, setEditorReason] = createSignal("Select a file first");
  createEffect(() => {
    const file = editorPath();
    setEditorReason(
      file ? "Checking the working tree…" : "Select a file first",
    );
    if (!file) return;
    const input = { ...snapshot(), path: file };
    const controller = new AbortController();
    const check = () => {
      request<boolean>("editor_status", input, controller.signal)
        .then((available) => {
          if (!controller.signal.aborted)
            setEditorReason(
              available
                ? ""
                : "No regular file at this path in the working tree",
            );
        })
        .catch((error) => {
          if (!controller.signal.aborted) setEditorReason(String(error));
        });
    };
    check();
    window.addEventListener("focus", check);
    onCleanup(() => {
      controller.abort();
      window.removeEventListener("focus", check);
    });
  });
  const watching: AbortController[] = [];
  async function openEditor(button = false) {
    // The button is beside the path of the main pane.
    const v = button ? viewer() : second.aimed();
    const target = v?.target();
    const position = v?.position();
    const line =
      target?.cell.line ??
      position?.active?.line ??
      position?.line ??
      display()?.document?.line();
    const other = v && v === second.viewer() ? second.shown()?.path : undefined;
    const path = other ?? editorPath();
    const file = basename(path ?? "");
    const input = { ...snapshot(), path, line };
    const control = new AbortController();
    let started = false;
    toast(`Opening ${file}…`);
    // An editor chosen just now counts, even while the choice is being saved.
    const waits = `Opening ${file} once the settings are saved…`;
    const wait = window.setTimeout(
      () => toast(waits, "kept"),
      behaviour("notify.brief_ms"),
    );
    await look.saved();
    clearTimeout(wait);
    setMessages((items) => items.filter((m) => m.text !== waits));
    try {
      const { body } = await response("open_editor", input, control.signal);
      // Each reply stays open while its editor may still fail. Watch the
      // newest three, because a browser limits its connections.
      if (watching.push(control) > 3) watching.shift()?.abort();
      if (!body) return;
      for await (const { name, error } of records(body)) {
        if (control.signal.aborted) return;
        if (error)
          toast(error, "kept", {
            action: "Choose an editor",
            run: () => {
              look.find("editor.command");
              modal("settings");
            },
          });
        else toast(`Opening ${file} in ${name}`);
        started = true;
      }
    } catch (e) {
      // Losing the connection later says nothing about the editor.
      if (!started && !control.signal.aborted)
        toast(`Could not open ${file} · ${reason(e)}`, "kept");
    } finally {
      const i = watching.indexOf(control);
      if (i >= 0) watching.splice(i, 1);
    }
  }
  // The entries that a comparison of two revisions touches, once the tree is there.
  function touchedHere() {
    const known = touched();
    if (!snapshot().base_revision) return;
    return known && sameSnapshot(known.at, snapshot()) ? known.ids : [];
  }
  // The source of the document that is open, at another place in it.
  function sourceAt(position?: Position) {
    const here = place();
    if (!here) return;
    batch(() => {
      move({
        ...here,
        range: undefined,
        kept: undefined,
        pointed: undefined,
        scrolled: undefined,
        change: undefined,
        position,
      });
      setRendered(false);
    });
  }
  // The next change from where the page is.
  function sourceAtChange(direction = 1, round = true) {
    sourceAt(inView());
    const id = navigation;
    afterLanding = () => {
      if (navigation !== id) return;
      if (!viewer()?.change(direction, round, false, true)) noChange(direction);
    };
  }
  const noChange = (direction: number) =>
    toast(`No ${direction > 0 ? "later" : "earlier"} change in this file`);
  function change(direction: number) {
    locations.seek();
    search.leave();
    const after = behaviour("viewer.after_last_change");
    if (display()?.document?.changed)
      return sourceAtChange(direction, after !== "stop");
    // On into the next file, where no list says which that is.
    const on =
      compared() &&
      (after === "next_file" || (after === "usual" && !items().length));
    const v = viewer();
    if (v?.change(direction, !on && after !== "stop")) return;
    if (after === "stop" && v) noChange(direction);
    if (!on || (!v && !drawn)) return;
    // A second press while the first one looks for the file does not skip it.
    const from = path();
    press({
      kind: "step",
      run: () => {
        if (path() === from)
          void stepFile(direction, direction > 0 ? "first" : "last");
      },
    });
  }
  const checkOff = () => {
    const file = !current() && markable();
    if (file && isMarked(file)) return "Mark as unread";
    if (file) return advances() ? "Mark as read and next" : "Mark as read";
    return behaviour("review.after_check") === "stay"
      ? "Check off"
      : "Check off and next";
  };
  function commands(): Command[] {
    // A load or a key can bring the comparison that a layout is chosen for.
    const compareOn = compared() || busy();
    const inSecond = second.active() === "second";
    return [
      ...comments.commands(),
      ...follow.commands(),
      {
        id: "close",
        enabled: !!activeThing(),
        run: () => activeThing()?.close(),
      },
      ...session.commands(),
      ...search.commands(),
      ...second.commands(),
      ...(inSecond ? second.steps() : []),
      { id: "find_file", run: () => modal("finder") },
      { id: "find_symbol", run: () => modal("find_symbol") },
      {
        id: "file_symbols",
        enabled: !!path(),
        run: () => modal("file_symbols"),
      },
      ...second.keysOf(inSecond ? second.viewer() : reader()),
      {
        id: "comment",
        enabled: documentMode() && editable() && !inSecond,
        run: commentOnSource,
      },
      {
        id: "copy_reference",
        enabled: !!second.reading() || documentMode(),
        run: () => copyLocation(true),
      },
      {
        id: "launcher",
        run: () => setLauncher(true),
      },
      {
        id: "left_panel",
        run: () => setSidebar(!sidebar()),
      },
      {
        id: "indexes",
        enabled: git(),
        run: toggleIndexes,
      },
      {
        id: "summary",
        enabled: !!review(),
        run: toggleSummary,
      },
      {
        id: "changes_since",
        name: comparedSince()
          ? wayBack()
          : num() > 1
            ? `What changed since revision ${lastSeen()}`
            : undefined,
        enabled: num() > 1,
        run: () => (comparedSince() ? whole() : since(lastSeen())),
      },
      {
        id: "revisions",
        enabled: latest() > 1,
        run: () => {
          setIndexes();
          setSummary("revisions");
        },
      },
      {
        id: "read_note",
        enabled: !!current()?.note,
        run: () => noteCard?.toggle(),
      },
      {
        id: "settings",
        run: () => modal("settings"),
      },
      {
        id: "policy",
        enabled: !!review(),
        run: () => modal("policy"),
      },
      { id: "respond", run: answer, enabled: canAnswer() },
      {
        name: "Undo answer",
        enabled: (entry()?.held?.due ?? 0) > Date.now(),
        run: () => {
          const now = entry();
          if (now) undo(now);
        },
      },
      { id: "add_item", run: () => modal("add"), enabled: editable() },
      { id: "next_item", run: () => step(1) },
      { id: "previous_item", run: () => step(-1) },
      {
        id: "next_range",
        enabled: ranges().length > 1,
        run: () => stepRange(1),
      },
      {
        id: "previous_range",
        enabled: ranges().length > 1,
        run: () => stepRange(-1),
      },
      {
        id: "tick_range",
        enabled: !!unticked(),
        run: () => {
          if (leavesSummary()) return;
          const at = unticked();
          if (at && rested()) check(at.item, true, false, at.range);
        },
      },
      {
        id: "current_item",
        run: () => {
          const item = selectedItem();
          if (item) go(item);
        },
      },
      {
        id: "check_off",
        name: checkOff(),
        run: tick,
        enabled: !!(selectedItem() || markable()),
      },
      {
        id: "open_editor",
        run: () => void openEditor(),
        enabled: !editorReason() || second.active() === "second",
      },
      {
        id: "reload",
        run: () => void reload(),
        enabled: live(),
      },
      { id: "reveal_file", run: () => reveal() },
      { id: "filter_files", run: () => reveal(true) },
      {
        id: "comparison",
        run: swapComparison,
        enabled: git(),
      },
      {
        id: "snapshot",
        enabled: git(),
        run: () =>
          document
            .querySelector<HTMLButtonElement>('.selector[aria-label="At"]')
            ?.click(),
      },
      {
        id: "repository",
        enabled: !!returnTo(),
        run: () => {
          const route = returnTo();
          if (route) open(route);
        },
      },
      {
        id: "compare_with",
        run: () => compare?.(),
        enabled: git(),
      },
      {
        id: "split",
        run: () => showSplit(),
        enabled: compareOn,
      },
      {
        id: "new_side",
        run: () => showNew(),
        enabled: compareOn,
      },
      {
        id: "changes_only",
        run: () => showChanges(),
        enabled: compareOn,
      },
      {
        id: "next_change",
        run: () => change(1),
        enabled: compareOn,
      },
      {
        id: "previous_change",
        run: () => change(-1),
        enabled: compareOn,
      },
      { id: "wrap", run: toggleWrap },
      {
        id: "markdown",
        run: toggleDocument,
        enabled: markdown(path()),
      },
      {
        id: "go_to_line",
        run: () => modal("line"),
        enabled: !!viewer(),
      },
      { id: "focus_code", run: focusReader },
      { id: "back", run: () => travel("back") },
      { id: "forward", run: () => travel("forward") },
      { id: "commands", run: () => modal("commands") },
      ...(["zoom_in", "zoom_out", "zoom_reset"] as const).map((id) => ({
        id,
        enabled: desktop,
        run: () => zoomBy(id),
      })),
    ];
  }
  function key(e: KeyboardEvent) {
    if (panel() || session.open() || e.defaultPrevented || !document.hasFocus())
      return;
    if (comments.visible() && is(e, "commands")) {
      e.preventDefault();
      modal("commands");
      return;
    }
    if (launcher() && is(e, "settings")) {
      e.preventDefault();
      modal("settings");
      return;
    }
    if (!launcher() && !comments.visible() && search.key(e)) return;
    if (closes(e)) {
      // Marked text goes before the pane, which stays open while a person reads.
      const thing = activeThing();
      const marks =
        is(e, "clear_selection") && thing?.el.matches(".secondPane")
          ? [viewer(), second.viewer()].find((v) => v?.marks())
          : undefined;
      const clear = marks?.commands().find((c) => c.id === "clear_selection");
      // The launcher covers the rest, and a jump on its way was asked for last.
      const close =
        launcher() && view()
          ? closeLauncher
          : follow.jumps()
            ? follow.close
            : (clear?.run ?? thing?.close);
      if (close) {
        e.preventDefault();
        close();
        return;
      }
      // The key still does what it does without one.
      setMessages((items) => items.filter((m) => m.toast !== "failed"));
      if (leaves(e) && document.activeElement?.matches("input,select,textarea"))
        focusReader();
    }
    if (!launcher() && moves(e)) return;
    // A held key does not go on once it is let go.
    if (e.repeat && keys().length) return;
    if (launcher() || !view()) return;
    // A list or panel with the focus scrolls with its own keys while a document
    // is open.
    const elsewhere =
      e.target instanceof Element &&
      !e.target.matches("body,.code,.secondHead *,.document,.document *");
    const own = elsewhere ? (display()?.document?.commands() ?? []) : [];
    heldDown = e.repeat;
    dispatch(
      commands().filter((c) => !own.some(({ id }) => id === c.id)),
      e,
    );
    heldDown = false;
  }
  // The browser answers later, and only where there is somewhere to go.
  function travel(way: "back" | "forward") {
    press({
      kind: "step",
      run: () => {
        refused = false;
        const { canGoBack, canGoForward } = window.navigation ?? {};
        if (way === "back" ? canGoBack : canGoForward) begin().travels = true;
        history[way]();
      },
    });
  }
  let refused = false;
  function back(e: PopStateEvent) {
    if (refused) {
      refused = false;
      const here = place();
      if (here && !comeBack()) remember(state(here));
      return;
    }
    // The place on screen, which a stopped load came back to.
    if (isCurrent() && !loading && !launcher()) return;
    const here = place();
    if (here) leave(state(here));
    const restore = () => open(left() ?? e.state ?? link(), "restore");
    if (loading?.travels) goOn(loading, restore);
    else restore();
  }
  // Nothing that was asked for is on its way any more.
  function stop() {
    // One that gets no answer does not hold up the next step too.
    asking = undefined;
    drop(true);
    moveOn();
  }
  const reopen = () => open(left() ?? history.state ?? link(), "restore");
  // The browser can bring a page back as it was when it was left. What it still
  // waited for then belongs to that visit.
  function comesBack(e: PageTransitionEvent) {
    // One that has nothing to show yet goes on starting.
    if (!e.persisted || (!view() && !launcher())) return;
    // It can have been on its way to another of its own entries.
    if (loading && !launcher() && !isCurrent()) reopen();
    else stop();
  }
  function leaving() {
    // Back leads out of this page. It can also fail, and then the keys work.
    if (loading?.travels) stop();
    const here = place();
    if (!here) return;
    const last = state(here);
    leave(last);
    // The window opens again there.
    if (desktop && isCurrent())
      document.dispatchEvent(
        new CustomEvent("rvw-left", { detail: JSON.stringify(last) }),
      );
  }
  // The place that the window was closed at, as the code is now.
  async function reopened(kept: Place) {
    const { target, review_id, revision, base_revision } = kept;
    if (!kept.exploration_id) return open(kept, "startup");
    let { exploration_id, match } = kept;
    const load = begin();
    try {
      const from = { review_id, revision, base_revision, exploration_id };
      const now = await capture({ from, refresh: true });
      if (loading !== load) return;
      if (now.exploration_id) exploration_id = now.exploration_id;
      if (now.exploration_id && target) {
        const as = { layout: "unified", changes_only: false } as const;
        const file = { path: target.path };
        const rows = openRows(query({ ...from, exploration_id }, file, as));
        // Only a file that is gone counts. The page says what else is wrong.
        const gone = await rows.ready.then(
          () => false,
          (e) => reason(e) === "This file is not in this version",
        );
        if (loading !== load) return;
        if (gone) {
          notify(`${target.path} is gone since the window was closed.`);
          return open({ ...from, exploration_id }, "startup");
        }
      }
    } catch {
      // Opening the version it had says whether that is there.
      if (loading !== load) return;
    }
    const newer = exploration_id !== kept.exploration_id;
    if (newer) match = unmarked(match);
    open({ ...kept, exploration_id, match, newer }, "startup");
  }
  onMount(() => {
    void look.load();
    window.addEventListener("resize", resize);
    window.addEventListener("keydown", resize, true);
    window.addEventListener("keydown", firstKey, true);
    follow.settings().catch(fail);
    started = loadBehaviour();
    document.addEventListener("keydown", key);
    window.addEventListener("popstate", back);
    window.addEventListener("beforeunload", leaving);
    window.addEventListener("pageshow", comesBack);
    window.addEventListener("focus", seenLauncher);
    document.addEventListener("visibilitychange", seenLauncher);
    const controller = new AbortController();
    document.addEventListener("rvw-updated", updated, {
      signal: controller.signal,
    });
    document.addEventListener(
      "rvw-stopped",
      (e) => {
        // The window can say it again at the end of a load.
        const text = (e as CustomEvent<string>).detail;
        setMessages((messages) => [
          ...messages.filter((m) => m.text !== text),
          { text, unreached: true },
        ]);
      },
      { signal: controller.signal },
    );
    document.addEventListener("rvw-open", opening, {
      signal: controller.signal,
    });
    for (const event of ["focusin", "input"])
      document.addEventListener(event, typed, { signal: controller.signal });
    window.addEventListener(
      "focus",
      () => {
        setIndexChange((n) => n + 1);
        // A stale index can become current again while the parser is answering.
        for (const v of [viewer(), second.viewer()])
          v?.rows.links.check().catch(() => {});
      },
      { signal: controller.signal },
    );
    const connection = (message: string) => {
      if (!message && offline()) {
        setMessages((messages) => messages.filter((m) => !m.unreached));
        if (!desktop)
          outdated().then(
            (old) => old && updated(),
            () => {},
          );
      }
      setOffline(message);
      if (!message) retryBehaviour();
      // The daemon answers, and does not send the interrupted show again.
      if (!message && interrupted && loading?.id === interrupted.id) landed();
    };
    stream(
      controller.signal,
      refresh,
      setting,
      connection,
      session,
      (repo) => {
        const affected = !repo || repo === scope();
        refreshIndexes([viewer(), second.viewer()], affected);
        follow.check();
        if (affected) setIndexChange((n) => n + 1);
      },
      build,
      marked,
    );
    // A link to the same address opens the place it names. The browser can give
    // it the state of the entry it replaces.
    const kept = !history.state && closedAt();
    const named = history.state ?? link();
    if (kept) void reopened(sound(kept));
    else {
      const last = pageLoad?.type !== "navigate" && left();
      open(last || named, "startup");
    }
    onCleanup(() => {
      navigation++;
      controller.abort();
      window.removeEventListener("resize", resize);
      window.removeEventListener("keydown", resize, true);
      window.removeEventListener("keydown", firstKey, true);
      document.removeEventListener("keydown", key);
      window.removeEventListener("popstate", back);
      window.removeEventListener("beforeunload", leaving);
      window.removeEventListener("pageshow", comesBack);
      window.removeEventListener("focus", seenLauncher);
      document.removeEventListener("visibilitychange", seenLauncher);
    });
  });
  const undo = ({ review: { id: review_id }, held }: Entry) =>
    act("undo_response", { review_id }, () => {
      if (held) putBack(review_id, held);
    });
  // A repository has no revisions, so nothing there is older than the newest.
  const latest = () => review()?.latest_revision ?? num();
  const stale = () => num() !== latest();
  const outcome = () => {
    const label = answerName(view()?.response) ?? review()?.status;
    return stale() ? `${label} · Revision ${num()}` : label;
  };
  // Whoever comes back has read the one that they answered.
  const lastSeen = () => {
    const seen = view()?.answered?.revision ?? 0;
    return seen && seen < num() ? seen : num() - 1;
  };
  // Whether the code is that of the revision, whatever it is compared with.
  const ownCode = () => {
    const head = shot()?.revision.payload.head;
    if (!head) return true;
    return !head.live && head.tree === rev()?.payload.head.tree;
  };
  const comparedSince = () => (ownCode() ? place()?.base_revision : undefined);
  const whole = () => compareWith(submittedBase());
  const since = (n: number) =>
    compareWith({
      name: `Revision ${n}`,
      run: () => {
        const { review_id, revision } = snapshot();
        changeSnapshot({ review_id, revision, base_revision: n, seek: true });
      },
    });
  // Summary covers the code that it leads to.
  const fromSummary =
    <T extends unknown[]>(go: (...to: T) => void) =>
    (...to: T) => {
      setSummary(false);
      go(...to);
      focusReader();
    };
  // The base of the revision that this one is compared with. A jump to a change or
  // another file keeps it.
  const against = createMemo(() => {
    const { review_id, base_revision } = snapshot();
    return base_revision ? `${review_id}/${base_revision}` : undefined;
  });
  createEffect(
    on(against, (asked) => {
      setComparedBase(undefined);
      if (!asked) return;
      const { review_id, base_revision: revision } = snapshot();
      request<View>("get_review", { review_id, revision })
        .then((v) => {
          if (against() === asked)
            setComparedBase(v.revision.payload.base?.commit ?? "");
        })
        .catch(fail);
    }),
  );
  // Whether the revision is on screen as the agent sent it.
  const asSent = () => !shot() && place()?.base_revision === undefined;
  const wayBack = () =>
    stale() ? `Back to revision ${num()}` : "Back to the whole review";
  // The way to the newest revision, from an older one.
  const toNewest = () => {
    if (!stale()) return;
    const news = !entry()?.opened;
    return {
      text: news
        ? "The agent has sent changes"
        : `Revision ${num()} of ${latest()}`,
      short: news ? "New changes" : `Revision ${num()}`,
      action: news ? "Open the new version" : "Back to the newest",
      news,
      run: () => switchTo(latest()),
    };
  };
  // What is on screen instead of the newest revision as the agent sent it, and
  // the way back.
  const standing = createMemo(() => {
    if (!review()) return;
    if (asSent()) return toNewest();
    const from = comparedSince();
    const other = compared() ? "Another comparison" : "No comparison";
    const changes = stale()
      ? `What changed from revision ${from} to ${num()}`
      : `What changed since revision ${from}`;
    return {
      text: from ? changes : other,
      short: from ? `Since revision ${from}` : other,
      action: wayBack(),
      news: false,
      run: whole,
    };
  });
  return (
    <div class="app">
      <Show when={view()}>
        {(data) => (
          <>
            <header class="top bar" data-area="top-bar" inert={launcher()}>
              <button
                type="button"
                class="panelButton"
                aria-label="Toggle left panel"
                aria-pressed={sidebar()}
                onClick={() => setSidebar(!sidebar())}
              >
                <Icon name="panel">
                  <path class="shade" d="M4.8 5v14M6 5v14M7.2 5v14" />
                </Icon>
              </button>
              <button
                type="button"
                class="brand btn"
                aria-label={`${repository()} · Launcher`}
                title={`${scope()} · ${tip("Reviews and repositories", "launcher")}`}
                aria-description={
                  arrivals()
                    ? `${arrivals()} new ${arrivals() === 1 ? "review" : "reviews"}`
                    : undefined
                }
                onClick={() => setLauncher(true)}
              >
                <span class="cut">{repository()}</span>
                <Show when={arrivals()} fallback={<Icon name="down" />}>
                  <span class="arrivals">{arrivals()}</span>
                </Show>
              </button>
              <Show when={title()}>
                {(title) => (
                  <h1 class="cut" title={title()}>
                    {title()}
                    <span class="rest" />
                  </h1>
                )}
              </Show>
              <Show when={review()?.mode === "blocking"}>
                <span class="badge">Blocking</span>
              </Show>
              <Show when={returnTo()}>
                {(here) => (
                  <button
                    class="link"
                    type="button"
                    aria-label="Back to repository"
                    title="Back to repository"
                    onClick={() => open(here())}
                  >
                    <Icon name="left" />
                    <span class="cut">Back to repository</span>
                  </button>
                )}
              </Show>
              {/* What it says comes and goes, and moves nothing beside it. */}
              <div class="spacer" classList={{ standing: !!review() }}>
                <Show when={standing()}>
                  {(now) => (
                    <button
                      type="button"
                      aria-label={`${now().text} · ${now().action}`}
                      title={`${now().text} · ${now().action}`}
                      onClick={() => now().run()}
                    >
                      <span
                        class="cut long"
                        classList={{ warning: now().news }}
                      >
                        {now().text}
                      </span>
                      <span
                        class="cut short"
                        classList={{ warning: now().news }}
                      >
                        {now().short}
                      </span>
                      <span class="link">{now().action}</span>
                      <Icon name={now().news ? "right" : "close"} />
                    </button>
                  )}
                </Show>
                {/* Beside what is on screen, the newest has a short form. */}
                <Show when={!asSent() && toNewest()}>
                  {(to) => (
                    <button
                      type="button"
                      class="newest"
                      classList={{ warning: to().news }}
                      aria-label={to().action}
                      title={to().action}
                      onClick={() => to().run()}
                    >
                      <span>{to().news ? to().short : "Newest"}</span>
                      <Icon name="right" />
                    </button>
                  )}
                </Show>
              </div>
              <button
                type="button"
                class="settingsButton"
                classList={{
                  warning: !!(policyWarning() ?? look.fileWarning()),
                }}
                aria-label="Settings"
                aria-haspopup="dialog"
                aria-description={policyWarning() ?? look.fileWarning()}
                title={look.fileWarning() ?? "Settings"}
                onClick={() => modal("settings")}
              >
                <Icon name="settings" />
              </button>
              <comments.Toggle />
              <Show when={reviewing()}>
                {(reviewData) => (
                  <>
                    <button
                      type="button"
                      class="summaryToggle"
                      aria-label="Summary"
                      title="Summary"
                      aria-expanded={!!summary()}
                      onClick={toggleSummary}
                    >
                      <Icon name="summary" />
                      <span>Summary</span>
                    </button>
                    <Show when={entry()?.held}>
                      <Hold
                        entry={reviewData().entry}
                        named={
                          stale() ||
                          reviewData().entry.held?.response.revision !== num()
                        }
                        undo={() => undo(reviewData().entry)}
                      >
                        <span class="answerDivider" aria-hidden="true" />
                      </Hold>
                    </Show>
                    <Show
                      when={canAnswer() && !entry()?.held}
                      fallback={
                        <Show when={!entry()?.held}>
                          <span
                            class="response cut"
                            classList={{ statusOnly: !data().response }}
                            title={outcome()}
                          >
                            {outcome()}
                          </span>
                        </Show>
                      }
                    >
                      <span class="answerDivider" aria-hidden="true" />
                      <button
                        type="button"
                        class="respond"
                        aria-haspopup="dialog"
                        title={tip("Respond", "respond")}
                        onClick={answer}
                      >
                        Respond
                      </button>
                    </Show>
                  </>
                )}
              </Show>
            </header>
            <div
              class="workspace"
              // Only a press slides the panel. Resizing the window does not.
              classList={{ slides: panelChoice() !== undefined }}
              inert={launcher()}
            >
              <button
                type="button"
                class="scrim"
                aria-label="Dismiss left panel"
                hidden={!sidebar()}
                inert={!sidebar()}
                onClick={dismissSidebar}
              />
              <aside
                ref={aside}
                data-area="side-panel"
                hidden={!sidebar()}
                inert={!sidebar()}
                onPointerEnter={goesTo}
                onInput={goesTo}
                // A press can bring the focus, and must not change the rows
                // under it.
                onFocusIn={(e) => {
                  if (!e.currentTarget.matches(":hover")) goesTo();
                }}
              >
                <Show when={!review() && waiting().length}>
                  <section class="waiting">
                    <div class="cap bar">
                      <span>Waiting reviews</span>
                    </div>
                    <For each={waiting()}>
                      {({ review: r }) => (
                        <button
                          type="button"
                          onClick={() => open({ review_id: r.id })}
                        >
                          <span class="cut">{r.title}</span>
                          {r.mode === "blocking" && (
                            <span class="badge">Blocking</span>
                          )}
                        </button>
                      )}
                    </For>
                  </section>
                </Show>
                <Show
                  when={review() || items().length || shot()?.list_title}
                  fallback={
                    <button
                      class="startList"
                      type="button"
                      onClick={() => modal("add")}
                    >
                      + Add to reading list
                    </button>
                  }
                >
                  <Reading
                    title={!review() ? shot()?.list_title : undefined}
                    lists={lists()}
                    list={listId()}
                    openList={(list) => open({ ...snapshot(), list })}
                    removeList={removeList}
                    items={items()}
                    checks={ticks().checks}
                    partial={ticks().partial}
                    range={rangeHere()}
                    changed={data().revision.changed}
                    touched={touchedHere()}
                    threads={data().threads}
                    selected={selectedId()}
                    editable={editable()}
                    hidden={hidden()}
                    toggle={() => setHidden(!hidden())}
                    open={(item, keyboard) => {
                      go(item, keyboard);
                      explorer()?.show(item.target.path);
                    }}
                    openRange={(item, range) => {
                      goRange(item, range);
                      explorer()?.show(item.target.path);
                    }}
                    check={(item, read, range) =>
                      check(item, read, false, range)
                    }
                    remove={remove}
                    add={() => modal("add")}
                  />
                  <Divider
                    size={listHeight}
                    label="Reading list height"
                    fail={fail}
                  />
                </Show>
                <Show when={policyWarning()}>
                  <button
                    type="button"
                    class="policy warning"
                    onClick={() => modal("policy")}
                  >
                    {policyWarning()} <Icon name="right" />
                  </button>
                </Show>
                <Explorer
                  snapshot={listed()}
                  shown={sameSnapshot(listed(), snapshot())}
                  chosen={chosen()}
                  marks={compared() ? readFiles(listed(), true) : undefined}
                  hidden={hideMarked()}
                  toggle={() => setHideMarked(!hideMarked())}
                  comparison={compared()}
                  scope={scope()}
                  defer={deferTree()}
                  path={path()}
                  membership={membership()}
                  list={listId()}
                  open={file}
                  bind={(api) => {
                    setExplorer(api);
                  }}
                  first={openFirst}
                  touched={(ids, empty) =>
                    setTouched({ at: listed(), ids, empty })
                  }
                />
              </aside>
              <Show when={sidebar()}>
                <Divider
                  size={panelWidth}
                  label="Side panel width"
                  fail={fail}
                />
              </Show>
              {/* For the style sheet. A :has() would look again at each row of code. */}
              <main data-second={second.place()}>
                <div class="readerHead">
                  <div class="toolbar bar" data-area="toolbar">
                    <Show
                      when={review() && behaviour("viewer.revisions_in_bar")}
                    >
                      <Show when={latest() > 1}>
                        <span class="revision">
                          <select
                            class="selector btn"
                            aria-label="Revision"
                            title={`Versions of this review the agent has sent. ${latest()} is the newest.`}
                            value={asked() ?? num()}
                            onChange={(e) =>
                              switchTo(Number(e.currentTarget.value))
                            }
                          >
                            <For
                              each={Array.from(
                                { length: latest() },
                                (_, i) => latest() - i,
                              )}
                            >
                              {(n) => (
                                <option
                                  value={n}
                                  selected={n === (asked() ?? num())}
                                >
                                  Revision {n}
                                </option>
                              )}
                            </For>
                          </select>
                          <Icon name="down" />
                        </span>
                      </Show>
                      <Show when={num() > 1}>
                        <button
                          type="button"
                          aria-label={`What changed since revision ${num() - 1}`}
                          title={`What changed since revision ${num() - 1}`}
                          onClick={() => since(num() - 1)}
                        >
                          Since revision {num() - 1}
                        </button>
                      </Show>
                    </Show>
                    <Selectors
                      snapshot={snapshot()}
                      payload={payload() as View["revision"]["payload"]}
                      git={git()}
                      base={base()}
                      shown={ahead().against}
                      busy={awaits("comparison")}
                      choose={(selection) => {
                        const { at, compare } = selection;
                        const run = () => void choose(selection);
                        if (at !== undefined) run();
                        else compareWith({ name: compare ?? undefined, run });
                      }}
                      revisions={behaviour("viewer.revisions_in_bar")}
                      revision={(n) => compareWith(earlier(n, true))}
                      focus={focusReader}
                      bind={(fn) => {
                        compare = fn;
                      }}
                    />
                    <div class="fileBar">
                      <div class="pathSlot">
                        <button
                          type="button"
                          class="path"
                          title={path()}
                          aria-description={
                            path() ? "Copy the full path" : undefined
                          }
                          onClick={() => copyLocation(false)}
                        >
                          <Show when={path()?.includes("/")}>
                            <span class="folders">
                              <bdi dir="ltr">
                                {`${path()?.split("/").slice(0, -1).join(" / ")} /`}
                              </bdi>
                            </span>
                          </Show>
                          <span class="name">
                            {basename(path() ?? "Files")}
                          </span>
                          <Show when={path()}>
                            <Icon name="copy" />
                          </Show>
                        </button>
                      </div>
                      <div class="tools">
                        <Show when={markdown(path())}>
                          <button type="button" onClick={toggleDocument}>
                            {documentMode() ? "Source" : "Rendered"}
                          </button>
                        </Show>
                        <Show
                          when={
                            (compared() || ahead().on || awaits("layout")) &&
                            !documentMode()
                          }
                          fallback={
                            <button
                              type="button"
                              aria-label="Wrap lines"
                              title={tip("Wrap lines", "wrap")}
                              aria-pressed={wrap()}
                              onClick={toggleWrap}
                            >
                              <Icon name="wrap" />
                            </button>
                          }
                        >
                          <ViewMenu
                            now={ahead()}
                            wrap={wrap()}
                            busy={awaits("layout")}
                            split={showSplit}
                            newOnly={() => showNew(true)}
                            changes={showChanges}
                            toggleWrap={toggleWrap}
                          />
                        </Show>
                        <button
                          type="button"
                          aria-label="Open in editor"
                          title={editorReason() || undefined}
                          aria-description={
                            editorReason() ||
                            (payload()?.head.live && !pending()
                              ? tip(
                                  "Open the file from the working tree",
                                  "open_editor",
                                )
                              : `${tip("Open the file from the working tree", "open_editor")}. You’re reading a snapshot. The file may differ.`)
                          }
                          class="editorTip"
                          disabled={!!editorReason()}
                          onClick={() => void openEditor(true)}
                        >
                          <Icon name="editor" />
                        </button>
                      </div>
                    </div>
                  </div>
                  {/* It is there for an entry without a note too, so that the bar and
                      the code are where they were for the one before. */}
                  <Show when={items().some((item) => item.note)}>
                    <div
                      class="noteSlot"
                      classList={{ opens: behaviour("viewer.expand_notes") }}
                    >
                      <Show when={current()?.note} keyed>
                        <Note
                          text={current()?.note ?? ""}
                          events={current()?.note_events}
                          // Under Summary a card that nobody asked for would show only at its edges.
                          view={noteView() ?? (noteRoom() && !summary())}
                          unasked={noteView() === undefined}
                          show={setNoteView}
                          close={closeNote}
                          bind={(card) => {
                            noteCard = card;
                          }}
                          // The code is laid out at the end of the next frame.
                          sized={() =>
                            requestAnimationFrame(() =>
                              requestAnimationFrame(() => fitNote()),
                            )
                          }
                          fail={fail}
                        />
                      </Show>
                    </div>
                  </Show>
                </div>
                <Show
                  when={
                    comparedBase() !== undefined &&
                    comparedBase() !== (rev()?.payload.base?.commit ?? "")
                  }
                >
                  <div class="banner">The submitted base also changed.</div>
                </Show>
                <Show when={watchError()}>
                  <div class="banner">{watchError()}</div>
                </Show>
                <session.Banner />
                <search.Bar />
                {/* It is there before its text, so that a reader is told of that. */}
                <div class="otherFiles" role="status" aria-atomic="false">
                  <Show when={pending()}>
                    <div class="banner">
                      Changed on disk <ReloadButton />
                    </div>
                  </Show>
                  <Show when={newer()?.stays && !pending()}>
                    <div class="banner">
                      <span class="wide">
                        Other files changed on disk. This is the version before.
                      </span>
                      <span class="narrow">Older version</span> <ReloadButton />
                    </div>
                  </Show>
                </div>
                <Code
                  pane="main"
                  frame={second.Panes}
                  place={openedAt() as Place}
                  empty={touched()?.at === listed() && !!touched()?.empty}
                  badge={[
                    arrival()?.badge ?? rangeLabel(),
                    compared() && newOnly() && baseVisit() && !documentMode()
                      ? "Split for old lines"
                      : "",
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                  oldComments={oldComments()}
                  input={input()}
                  offline={!!offline()}
                  renamed={newName}
                  onward={() =>
                    (locations.list()?.locations.length ?? 0) > 1
                      ? tip(
                          "",
                          "next_location",
                          ". ",
                          " goes on to the next result.",
                        )
                      : ""
                  }
                  wrap={wrap()}
                  rendered={rendered()}
                  toChanges={sourceAtChange}
                  toLine={(side, line) =>
                    sourceAt({ side, line, active: { side, line, column: 1 } })
                  }
                  discussions={comments.openOn}
                  editorPath={setEditorPath}
                  openEditor={
                    editorReason() ? undefined : () => void openEditor(true)
                  }
                  openLink={openLink}
                  say={(text) => toast(text, "failed")}
                  source={setSource}
                  viewer={(v) => {
                    // Leaving a file dismisses its comments. Arriving in the
                    // same file must leave an already open Comments menu alone.
                    if (!v) comments.close(false);
                    setViewer(v);
                    if (v && takeFocus()) {
                      second.toMain();
                      v.focus();
                    }
                  }}
                  report={setStatus}
                  display={setDisplay}
                  expand={expandRemoved}
                  takeFocus={takeFocus}
                  fail={fail}
                  ready={() => {
                    setReady(true);
                    setPainted(snapshot());
                  }}
                  follow={() => void follow.follow("definition")}
                  moved={() => follow.moved("main")}
                  pressed={() => second.viewer()?.clearMark()}
                  beginJump={() => {
                    // After a jump there the keys are for the main pane.
                    second.toMain();
                    return locations.beginJump();
                  }}
                  landed={() => {
                    drawn = true;
                    if (rest) rests = performance.now() + rest;
                    rest = 0;
                    rereads = false;
                    drew();
                    afterLanding();
                    afterLanding = () => {};
                    fitNote(true);
                    if (discussion?.id === navigation) discussion.show();
                    discussion = undefined;
                  }}
                >
                  <search.Panel />
                </Code>
                <follow.Status />
              </main>
              <comments.Menu />
              {/* A new version stays in the same panel, which keeps the focus. */}
              <Show when={indexes()}>
                <Indexes
                  snapshot={snapshot()}
                  side={indexes() ?? "head"}
                  compared={compared()}
                  changed={indexChange()}
                  close={toggleIndexes}
                />
              </Show>
              <Show when={summary()}>
                <Summary
                  view={data() as View}
                  revisions={summary() === "revisions"}
                  since={lastSeen()}
                  shown={!!comparedSince()}
                  asSent={asSent()}
                  back={wayBack()}
                  whole={fromSummary(whole)}
                  changes={fromSummary(since)}
                  read={fromSummary(switchTo)}
                  close={() => setSummary(false)}
                  changeMode={(mode) =>
                    act("amend_review", {
                      ...destination(),
                      mode,
                      key: crypto.randomUUID(),
                    })
                  }
                />
              </Show>
            </div>
            <footer class="bar" data-area="status-bar" inert={launcher()}>
              <button
                type="button"
                class="commandsButton"
                onClick={() => modal("commands")}
              >
                <Keys id="commands" first />
                Commands
              </button>
              <comments.Controls
                instead={
                  documentMode() && editable() ? commentOnSource : undefined
                }
              />
              <session.Controls />
              <button
                type="button"
                title={tip(
                  "Search all files",
                  "find",
                  " · ",
                  " searches the open file",
                )}
                onClick={() => search.start("all")}
              >
                <Keys id="find_all" first />
                Search all files
              </button>
              <button
                type="button"
                disabled={!items().length && !compared()}
                onClick={() => step(1)}
              >
                <Keys id="next_item" first />
                Next
              </button>
              <button
                type="button"
                disabled={!current() && !markable()}
                onKeyDown={(e) => e.repeat && e.preventDefault()}
                onClick={tick}
              >
                <Keys id="check_off" first />
                {checkOff()}
              </button>
              <button type="button" onClick={() => reveal()}>
                <Keys id="reveal_file" first />
                Explorer
              </button>
              <span class="cut">
                {/* In here it takes no room from the buttons, which could wrap. */}
                <output>{building()}</output>
                {named()}{" "}
                {standing() && ownCode() ? ` · Revision ${num()}` : ""}
              </span>
              <Show when={git()}>
                <button
                  type="button"
                  class="link indexSource"
                  title={tip("Repository indexes", "indexes")}
                  aria-expanded={!!indexes()}
                  onClick={toggleIndexes}
                >
                  Indexes
                  {status().indexed !== undefined &&
                    (status().indexed ? " · SCIP" : " · Parser")}
                </button>
              </Show>
            </footer>
            <comments.Popup />
            <session.Popup />
            <Switch>
              <Match when={panel() === "respond"}>
                <Respond
                  view={data() as View}
                  unsent={comments.unsent()}
                  drafts={() => {
                    closePanel();
                    comments.list();
                  }}
                  close={closePanel}
                  saved={saving.done}
                  sent={(submitted) => {
                    if (
                      submitted.entry.review.id !== review()?.id ||
                      submitted.revision.revision !== num()
                    )
                      return;
                    trackDelivery(
                      `${submitted.entry.review.id}/${submitted.revision.revision}`,
                    );
                    closePanel();
                    refresh().catch(fail);
                  }}
                />
              </Match>
              <Match when={panel() === "finder"}>
                <Finder
                  snapshot={newest()}
                  open={file}
                  close={closePanel}
                  symbols={modal}
                />
              </Match>
              <Match
                when={panel() === "find_symbol" || panel() === "file_symbols"}
              >
                <Symbols
                  snapshot={snapshot()}
                  file={symbolsFile()}
                  here={panel() === "file_symbols"}
                  open={(place, there) => {
                    const { signal } = new AbortController();
                    if (there)
                      second
                        .open(snapshot(), place, signal, () => true)
                        .catch(fail);
                    else visit(snapshot(), place);
                  }}
                  close={closePanel}
                />
              </Match>
              <Match when={panel() === "commands"}>
                <Palette
                  commands={commands()}
                  change={() => {
                    look.choose("Shortcuts");
                    modal("settings");
                  }}
                  close={closePanel}
                  symbols={modal}
                />
              </Match>
              <Match when={panel() === "add"}>
                <AddItem
                  items={items()}
                  destination={destination()}
                  path={path()}
                  close={closePanel}
                  added={(item) => {
                    closePanel();
                    refresh()
                      .then(() => go(item))
                      .catch(fail);
                  }}
                />
              </Match>
              <Match when={panel() === "line"}>
                <Overlay title="Go to line" close={closePanel}>
                  <form
                    onSubmit={(e) => {
                      e.preventDefault();
                      const dialog = e.currentTarget;
                      const form = new FormData(dialog);
                      // Past any file, but still a number for the daemon.
                      const line = Math.min(
                        Number(form.get("line")),
                        Number.MAX_SAFE_INTEGER,
                      );
                      const side =
                        form.get("side") === "base" ? "base" : "head";
                      const v = viewer();
                      if (!v || dialog.inert) return;
                      // Keep commands scoped to this dialog while the row is
                      // being located. Escape or a new view cancels the jump.
                      dialog.inert = true;
                      v.rows
                        .destination(side, line)
                        .then((i) => {
                          if (!dialog.isConnected) return;
                          if (viewer() !== v) {
                            dialog.inert = false;
                            return;
                          }
                          closePanel();
                          locations.seek();
                          // A line out of view is a step that Back undoes.
                          const here = place();
                          if (here && v.inView(side, line) === undefined) {
                            save();
                            search.leave();
                            remember(state(here));
                          } else search.leave();
                          if (i !== undefined) v.jump(i, side);
                          else v.open({ side, line, column: 1 }).catch(fail);
                        })
                        .catch((error) => {
                          if (dialog.isConnected) {
                            dialog.inert = false;
                            fail(error);
                          }
                        });
                    }}
                  >
                    <Show
                      when={!showingNew() && viewer()?.rows.page?.base.lines}
                    >
                      <select name="side" aria-label="Line side">
                        <Show when={viewer()?.rows.page?.head.lines}>
                          <option value="head" selected>
                            Head
                          </option>
                        </Show>
                        <option value="base">Base</option>
                      </select>
                    </Show>
                    <input
                      data-first
                      name="line"
                      aria-label="Line number"
                      type="number"
                      min="1"
                      required
                    />
                    <button type="submit" class="btn">
                      Go
                    </button>
                  </form>
                </Overlay>
              </Match>
            </Switch>
          </>
        )}
      </Show>
      <Show when={launcher()}>
        <Launcher
          settings={() => modal("settings")}
          fileWarning={look.fileWarning()}
          inbox={inbox()}
          loaded={initialized()}
          failed={!initialized() && !!offline()}
          active={review()?.id ?? shot()?.repo}
          explore={(repo) => explore(repo)}
          openList={({ repo, list_id }) => explore(repo, list_id)}
          close={closeLauncher}
          typed={() => forget()}
          news={news()}
          seen={(ids) => {
            lookedAt(ids);
            setMessages((messages) =>
              messages.filter((m) => !ids.includes(m.review ?? "")),
            );
          }}
          open={(review_id) => open({ review_id })}
          resolve={(review_id) => act("close_review", { review_id })}
          setFlag={(review_id, flagged) =>
            act("set_flag", { review_id, flagged })
          }
          undo={undo}
        />
      </Show>
      <Show when={panel() === "settings" || panel() === "policy"}>
        <Overlay
          title="Settings"
          area="settings"
          class="reviewSettings"
          close={closePanel}
        >
          <look.Controls first={panel() !== "policy"}>
            <Show when={!launcher() && reviewing()}>
              {(data) => (
                <ReviewPolicy
                  revision={data().revision}
                  first={panel() === "policy"}
                />
              )}
            </Show>
          </look.Controls>
        </Overlay>
      </Show>
      <section
        class="messages"
        data-area="notices"
        aria-live="polite"
        ref={notices}
      >
        <Show when={offline()}>
          <div class="bar" ref={fades}>
            <span>{offline()}</span>
          </div>
        </Show>
        <Show when={!repeats(unread()) && unread()}>
          <div class="bar" ref={fades}>
            <span>{unread()}</span>
          </div>
        </Show>
        <For
          each={messages().filter(
            (m) =>
              m.text !== offline() &&
              (!m.review || (!launcher() && waits(m.review))),
          )}
        >
          {(message) => {
            const dismiss = () => {
              setMessages((items) => items.filter((m) => m !== message));
              message.dismissed?.();
            };
            // A notice on screen follows the setting too.
            createEffect(() => {
              const seconds = message.passes && behaviour("notify.seconds");
              if (seconds) onCleanup(later(seconds * 1000, dismiss));
            });
            return (
              <div
                class="bar"
                ref={fades}
                classList={{
                  appearanceNotice: !!message.appearance,
                  brief: message.toast === "brief",
                }}
              >
                <span>{message.text}</span>
                <Show when={message.action}>
                  <button
                    type="button"
                    class="link"
                    onClick={() => {
                      message.run?.();
                      // The page that opens takes an offer along.
                      if (!message.unsaved && !message.offers) dismiss();
                    }}
                  >
                    {message.action}
                  </button>
                </Show>
                <Show when={message.refuse}>
                  <button
                    type="button"
                    class="link"
                    onClick={() => {
                      message.refuse?.();
                      dismiss();
                    }}
                  >
                    No
                  </button>
                </Show>
                <Show when={message.toast !== "brief" && !message.refuse}>
                  <button
                    type="button"
                    aria-label="Dismiss"
                    // Whoever types goes on.
                    onMouseDown={(e) => e.preventDefault()}
                    onClick={dismiss}
                  >
                    <Icon name="close" />
                  </button>
                </Show>
              </div>
            );
          }}
        </For>
      </section>
    </div>
  );
}
