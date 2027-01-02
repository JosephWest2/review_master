import {
  batch,
  createEffect,
  createMemo,
  createSignal,
  For,
  on,
  onCleanup,
  onMount,
  Show,
  untrack,
} from "solid-js";
import { basename, type Comparison, request } from "./api";
import { behaviour, starting } from "./behaviour";
import { Count } from "./Count";
import { closes, control } from "./commands";
import { Heading } from "./Heading";
import { Icon } from "./Icon";
import { listSpacing, rowsInView } from "./look";
import type { Marks } from "./marks";
import { nameTip } from "./nameTip";
import { search } from "./searchStream";
import { lineHeight, mostRows } from "./viewer/paint";
import type { FileInfo } from "./viewer/rows";

interface File extends FileInfo {
  items: string[];
}
// A folder, with the number of changed files in it, and of all.
interface Folder {
  folder: string;
  count: number;
  files: number;
}
export interface Page {
  total: number;
  unfiltered_total: number;
  offset: number;
  // Where the file that was asked for is in the list, or would be.
  position: number | null;
  next: number | null;
  files: File[];
  // Instead of the files, when they are more than one page: what is directly in the
  // folders that were asked for.
  folders?: Record<string, (File | Folder)[]>;
  // The one to open when nothing else says which.
  first: { path: string; changed: boolean } | null;
  touched: string[];
  omitted: { head: { count: number }; base: { count: number } };
  maybe_changed: { count: number; paths: string[] };
  notices: string[];
}
interface Branch {
  name: string;
  path: string;
  depth: number;
  children: Map<string, Branch>;
  // The changed files in it, and all of them.
  count: number;
  files: number;
  file?: File;
  // A folder whose content was not read yet.
  waits?: boolean;
}
function branch(path: string, depth: number): Branch {
  const name = basename(path);
  return { name, path, depth, children: new Map(), count: 0, files: 0 };
}
function append(root: Branch, file: File) {
  let parent = root;
  const names = file.path.split("/");
  for (const [i, name] of names.entries()) {
    if (file.status) parent.count++;
    parent.files++;
    const leaf = i === names.length - 1;
    const key = leaf ? name : `${name}/`;
    let node = parent.children.get(key);
    if (!node) {
      node = branch(names.slice(0, i + 1).join("/"), i + 1);
      parent.children.set(key, node);
    }
    parent = node;
  }
  parent.file = file;
}
// The folders above a file, from the root on.
function above(path: string) {
  const names = path.split("/").slice(0, -1);
  return ["", ...names.map((_, i) => names.slice(0, i + 1).join("/"))];
}
// Puts what was read into its folders. Those that are filled already stay.
function fill(root: Branch, folders: NonNullable<Page["folders"]>) {
  for (const path of Object.keys(folders).sort()) {
    let node: Branch | undefined = root;
    for (const name of path ? path.split("/") : [])
      node = node?.children.get(`${name}/`);
    if (!node?.waits) continue;
    node.waits = false;
    for (const row of folders[path]) {
      const folder = "folder" in row;
      const child = branch(folder ? row.folder : row.path, node.depth + 1);
      if (folder) {
        const { count, files } = row;
        Object.assign(child, { count, files, waits: true });
      } else child.file = row;
      node.children.set(folder ? `${child.name}/` : child.name, child);
      if (node === root)
        root.count += folder ? row.count : Number(!!row.status);
    }
  }
}
// Keep the mappings next to the bundled Symbols subset. Try exact filenames
// before extensions so Cargo.lock and package-lock.json can share a glyph.
const icons = new Map<string, string>();
for (const [icon, patterns] of Object.entries({
  rust: ".rs",
  gear: ".toml .ini .cfg .conf .env",
  lock: ".lock package-lock.json",
  git: ".gitignore .gitattributes .gitmodules .gitconfig",
  license: "license license-apache license-mit license.md license.txt",
  editorconfig: ".editorconfig",
  markdown: ".md .mdx .markdown",
  "brackets-yellow": ".json .jsonc .jsonl",
  yaml: ".yaml .yml",
  text: ".txt",
  node: "package.json",
  tsconfig: "tsconfig.json",
  ts: ".ts .mts .cts",
  js: ".js .mjs .cjs",
  react: ".jsx",
  "react-ts": ".tsx",
  vue: ".vue",
  svelte: ".svelte",
  "code-orange": ".html .htm",
  "brackets-purple": ".css .scss .less",
  xml: ".xml",
  python: ".py .pyi .pyw",
  java: ".java",
  kotlin: ".kt .kts",
  go: ".go",
  c: ".c",
  h: ".h",
  cplus: ".cpp .cc .cxx .hpp .hxx .hh .ipp .tcc .inl .cppm",
  csharp: ".cs",
  php: ".php",
  ruby: ".rb",
  swift: ".swift",
  zig: ".zig",
  lua: ".lua",
  shell: ".sh .bash .zsh .fish",
  docker: "dockerfile .dockerfile",
  database: ".sql .sqlite .db",
  svg: ".svg",
  image: ".png .jpg .jpeg .gif .ico .webp .bmp .avif",
  compressed: ".zip .gz .tar .xz .bz2 .7z",
})) {
  for (const pattern of patterns.split(" ")) icons.set(pattern, icon);
}

// Files in one page. A tree with more is read folder by folder.
const limit = 4096;
// The same with a filter, which has no folders to open one by one.
const many = 16384;

function treeIcon(node: Branch) {
  const name = node.name.toLowerCase();
  if (!node.file) return name === "src" ? "folder-orange-code" : "folder";
  const dot = name.lastIndexOf(".");
  return (
    icons.get(name) ??
    (dot > 0 ? icons.get(name.slice(dot)) : undefined) ??
    "document"
  );
}

// A regular expression, or file patterns.
type Paths = string | string[];
export interface Filters {
  include?: Paths | null;
  exclude?: Paths | null;
  contains?: string | null;
  lacks?: string | null;
  changed?: boolean | null;
}
// What one of the two path fields holds.
function pathField() {
  const [text, setText] = createSignal("");
  const [regex, setRegex] = createSignal(false);
  return {
    text,
    setText,
    regex,
    setRegex,
    value(): Paths | undefined {
      if (regex()) return text() || undefined;
      // A comma in braces is part of its pattern.
      const all = text().match(/(?:\{[^}]*\}|[^,])+/g) ?? [];
      const patterns = all.map((p) => p.trim()).filter(Boolean);
      return patterns.length ? patterns : undefined;
    },
    set(paths?: Paths | null) {
      setRegex(!!paths && typeof paths === "string");
      setText(typeof paths === "string" ? paths : (paths?.join(", ") ?? ""));
    },
  };
}

export interface ExplorerActions {
  filters: () => Filters;
  patch: (files: Filters | null) => void;
  reveal: () => void;
  show: (path: string) => void;
  filter: () => void;
}
export function Explorer(props: {
  snapshot: Comparison;
  // It is the version on screen, whose index is built next.
  shown: boolean;
  // What a person chose to look at. It stays while the versions of a working tree
  // come one after the other.
  chosen: string;
  scope: string;
  defer: boolean;
  path?: string;
  comparison: boolean;
  membership: string;
  // The changed files that the person has read, in a comparison.
  marks?: Marks;
  hidden: boolean;
  toggle: () => void;
  open: (path: string) => void;
  bind: (actions: ExplorerActions) => void;
  first: (path: string, changed: boolean) => void;
  // The repository's reading list whose entries are marked.
  list?: string;
  // The reading list's entries for the changed files of the snapshot.
  touched: (ids: string[], empty: boolean) => void;
}) {
  let filterButton!: HTMLButtonElement;
  let tree!: HTMLDivElement, includeField!: HTMLInputElement;
  const [expanded, setExpanded] = starting("explorer.open");
  const [panel, setPanel] = createSignal(false);
  const include = pathField();
  const exclude = pathField();
  const [contains, setContains] = createSignal("");
  const [lacks, setLacks] = createSignal("");
  const [changed, setChanged] = starting("explorer.changed_only");
  const [errors, setErrors] = createSignal<Record<string, string>>({});
  const [failure, setFailure] = createSignal("");
  const [scanNotice, setScanNotice] = createSignal("");
  const [count, setCount] = createSignal(0);
  const [total, setTotal] = createSignal(0);
  const [loaded, setLoaded] = createSignal(0);
  const [more, setMore] = createSignal(false);
  const [root, setRoot] = createSignal(branch("", 0), { equals: false });
  const [toggles, setToggles] = createSignal(new Map<string, boolean>());
  const [cursor, setCursor] = createSignal(0);
  const [start, setStart] = createSignal(0);
  const [size, setSize] = createSignal(21);
  const [height, setHeight] = createSignal(400);
  const [warning, setWarning] = createSignal("");
  const [doubtful, setDoubtful] = createSignal("");
  const filtered = () => count() > 0;
  const opened = (node: Branch) =>
    toggles().get(node.path) ?? (node.depth === 0 || filtered());
  // Open folders on screen whose content is to be read.
  let empty: string[] = [];
  const marks = createMemo(() => props.marks);
  // Marks come and go with the row at the top and the chosen one in place.
  const [read, setRead] = createSignal<Set<string>>(new Set());
  const [hiding, setHiding] = createSignal(false);
  createEffect(() => {
    const next = marks()?.read ?? new Set<string>();
    const hidden = props.hidden;
    untrack(() => {
      const old = read();
      const same = next.size === old.size && [...next].every((p) => old.has(p));
      if (same && hidden === hiding()) return;
      rearrange(() => {
        setRead(next);
        setHiding(hidden);
      });
    });
  });
  // How many files of the tree are marked in each folder. One that was not read yet
  // is as sure to have them, because marked files are among the changed ones.
  const readIn = createMemo(() => {
    const result = new Map<string, number>();
    for (const path of read()) {
      const folders: string[] = [];
      let node: Branch | undefined = root();
      for (const key of path.split(/(?<=\/)/)) {
        folders.push(node.path);
        if (node.waits) break;
        node = node.children.get(key);
        if (!node) break;
      }
      if (node?.file || node?.waits)
        for (const folder of folders)
          result.set(folder, (result.get(folder) ?? 0) + 1);
    }
    return result;
  });
  const isRead = (node: Branch) =>
    node.file
      ? read().has(node.path)
      : node.count > 0 && readIn().get(node.path) === node.count;
  // What is open stays, and so do files that have not changed.
  const isHidden = (node: Branch) =>
    hiding() &&
    node.depth > 0 &&
    isRead(node) &&
    (node.file
      ? node.path !== props.path && node.file.previous !== props.path
      : node.count === node.files && !props.path?.startsWith(`${node.path}/`));
  const flat = createMemo(() => {
    const result: Branch[] = [];
    empty = [];
    const join = behaviour("explorer.join_folders");
    // Another order comes with the next list, which keeps the row at the top.
    const order = untrack(() => behaviour("explorer.order"));
    function visit(first: Branch, depth: number) {
      // Keep the repository root separate. A later page may add siblings,
      // so fold only the displayed rows, leaving the source tree intact.
      let node = first;
      while (join && depth && node.children.size === 1) {
        const child = node.children.values().next().value;
        if (!child || child.file) break;
        node = child;
      }
      if (node === first && node.depth === depth) result.push(node);
      else {
        const name = node.path.slice(first.path.length - first.name.length);
        result.push({ ...node, name, depth });
      }
      if (node.waits && opened(node)) empty.push(node.path);
      if (!node.file && opened(node)) {
        const inside = [...node.children.values()];
        if (order === "folders_first")
          inside.sort((a, b) => Number(!!a.file) - Number(!!b.file));
        for (const child of inside)
          if (!isHidden(child)) visit(child, depth + 1);
      }
    }
    visit(root(), 0);
    return result;
  });
  const {
    scroll: scrolled,
    place,
    renumbered,
  } = rowsInView(
    () => tree,
    size,
    setStart,
    cursor,
    () => scroll(cursor(), true),
  );
  // A new size of the tree moves it only as far as it takes.
  function scroll(i: number, resized = false) {
    if (i < 0 || i >= flat().length) return;
    setCursor(i);
    const y = i * size();
    if (y < tree.scrollTop || y + size() > tree.scrollTop + tree.clientHeight)
      tree.scrollTop =
        resized && y > tree.scrollTop
          ? y + size() - tree.clientHeight
          : Math.max(0, y - (resized ? 0 : tree.clientHeight / 2));
    scrolled();
    // A shorter name can end left of what a panel scrolled sideways shows.
    // Go back only as far as it takes to have it in view.
    const row = tree.querySelector(`#file-${i}`);
    const icon = row?.querySelector(".treeIcon")?.getBoundingClientRect();
    const name = row?.querySelector(".cut")?.getBoundingClientRect();
    if (!icon || !name) return;
    const left = tree.getBoundingClientRect().left;
    const back = Math.max(
      icon.left - 2 * size() - left,
      name.right - left - tree.clientWidth,
    );
    if (back < 0) tree.scrollLeft += back;
  }
  // The folder being opened. Rows that scroll into view are simply there.
  let unfolding: string | undefined;
  function toggle(node: Branch) {
    if (node.file) {
      props.open(node.path);
      return;
    }
    unfolding = opened(node) ? undefined : node.path;
    setToggles(new Map(toggles()).set(node.path, !opened(node)));
    unfolding = undefined;
  }
  // The folders as they were left without a filter, which opens every folder.
  let kept = { scope: props.scope, toggles: toggles() };
  let revealed: string | undefined;
  // What the tree was last asked for in full, apart from the version.
  let asked: string | undefined;
  // Only the files changed. The folders, the row at the top and the chosen one
  // stay, or the nearest ones that are left.
  const replace = (next: Branch) => rearrange(() => setRoot(next));
  function rearrange(change: () => void) {
    const old = flat();
    const chosen = cursor();
    let rows = new Map<string, number>();
    const now = (row: number) => {
      let i = Math.min(row, old.length - 1);
      while (i > 0 && !rows.has(old[i].path)) i--;
      return rows.get(old[i]?.path) ?? 0;
    };
    renumbered(() => {
      change();
      rows = new Map(flat().map((node, i) => [node.path, i]));
      setCursor(now(chosen));
    }, now);
  }
  const reads = new Set<string>();
  async function load(paths: string[]) {
    const asked = paths.filter((path) => !reads.has(path));
    if (!asked.length) return;
    for (const path of asked) reads.add(path);
    const { snapshot } = props;
    try {
      const page = await request<Page>("file_tree", {
        ...snapshot,
        list_id: props.list,
        folders: asked,
        limit,
      });
      // Another version reads its open folders itself.
      if (!page.folders || snapshot !== props.snapshot) return;
      fill(root(), page.folders);
      setRoot(root());
    } catch (e) {
      if (snapshot === props.snapshot) setFailure(String(e));
    } finally {
      for (const path of asked) reads.delete(path);
      // Folders of the version that came meanwhile may have waited for this.
      if (snapshot !== props.snapshot) setRoot(root());
    }
  }
  createEffect(() => {
    flat();
    if (empty.length) void load(empty);
  });
  const follows = () => behaviour("explorer.follow");
  // `wanted` counts again once the folders on the way have been read.
  function reveal(path?: string, wanted = () => true) {
    if (!path || !wanted()) return;
    const toggled = new Map(toggles());
    const names = path.split("/");
    let parent = root();
    for (const name of names.slice(0, -1)) {
      toggled.set(parent.path, true);
      const next = parent.children.get(`${name}/`);
      if (!next) return;
      parent = next;
      if (parent.waits) {
        const all = above(path);
        // An older version has folders that this one does not have.
        void load(all).then(() => !parent.waits && reveal(path, wanted));
        return;
      }
    }
    if (!parent.children.has(names.at(-1) ?? "")) return;
    toggled.set(parent.path, true);
    setToggles(toggled);
    revealed = path;
    queueMicrotask(() =>
      scroll(
        flat().findIndex(
          (n) => n.file?.path === path || n.file?.previous === path,
        ),
      ),
    );
  }
  createEffect(() => {
    const path = props.path;
    root();
    const follow = follows();
    untrack(() => {
      if (follow && revealed !== path) reveal(path, follows);
    });
  });
  const filtering = () => expanded() && panel();
  function showFilter(show: boolean) {
    setExpanded(true);
    setPanel(show);
    if (show) includeField.focus();
    else filterButton.focus();
  }
  onMount(() => {
    const observer = new ResizeObserver(() => {
      setHeight(tree.clientHeight);
      setSize(lineHeight(tree));
    });
    observer.observe(tree);
    onCleanup(() => observer.disconnect());
    // Rows of another height can leave the size of the tree as it was.
    createEffect(on(listSpacing, () => setSize(lineHeight(tree))));
    props.bind({
      filters: () => ({
        include: include.value(),
        exclude: exclude.value(),
        contains: contains() || undefined,
        lacks: lacks() || undefined,
        changed: changed() || undefined,
      }),
      patch: (f) => {
        if (!f || "include" in f) include.set(f?.include);
        if (!f || "exclude" in f) exclude.set(f?.exclude);
        if (!f || "contains" in f) setContains(f?.contains ?? "");
        if (!f || "lacks" in f) setLacks(f?.lacks ?? "");
        if (!f || "changed" in f) setChanged(f?.changed ?? false);
      },
      reveal: () => {
        setExpanded(true);
        requestAnimationFrame(() => {
          reveal(props.path);
          tree.focus();
        });
      },
      show: (path) => reveal(path, follows),
      filter: () => showFilter(true),
    });
  });
  // The list on screen is older than what was asked for. A small tree is read
  // before anyone could see the word.
  const [behind, setBehind] = createSignal(false);
  let late: ReturnType<typeof setTimeout> | undefined;
  function caughtUp() {
    clearTimeout(late);
    late = undefined;
    setBehind(false);
  }
  // The read under way, and the one after it.
  let reading:
    | { of: string; stop: AbortController; next?: () => void; heard: number }
    | undefined;
  onCleanup(() => {
    caughtUp();
    reading?.stop.abort();
  });
  createEffect(() => {
    late ??= setTimeout(() => setBehind(true), 300);
    if (props.defer) return;
    const snapshot = props.snapshot,
      navigation = untrack(() => props.shown),
      scope = props.scope;
    const filters = {
      include: include.value(),
      exclude: exclude.value(),
      changed_only: props.comparison && changed(),
    };
    // Another order moves the rows and asks for nothing else.
    const folders_first = behaviour("explorer.order") === "folders_first";
    // Membership is independent of check-offs and notes.
    const membership = props.membership;
    const list_id = untrack(() => props.list);
    const needle = contains();
    const absent = lacks();
    const contentFilters = Number(!!needle) + Number(!!absent);
    const question = JSON.stringify([scope, filters, needle, absent]);
    const stop = new AbortController();
    const { signal } = stop;
    let again = false;
    // The ones that are open, or will be.
    const folders = () => {
      const left =
        kept.scope === scope && filtered() ? kept.toggles : toggles();
      const open = [...left].filter(([, open]) => open).map(([path]) => path);
      return [...new Set([...open, ...above(untrack(() => props.path) ?? "")])];
    };
    async function read() {
      again = question === asked;
      if (!again) asked = undefined;
      setFailure("");
      setScanNotice("");
      if (filters.include || filters.exclude || contentFilters)
        await new Promise((resolve) => setTimeout(resolve, 100));
      if (signal.aborted) return;
      const invalid: Record<string, string> = {};
      const rootNode = branch("", 0);
      rootNode.name = basename(scope);
      let offset: number | null = 0;
      // What a search found, whose status and place on the list are asked for.
      let found = Promise.resolve();
      let scanning = !!contentFilters,
        paging = true,
        started = false,
        shown = 0;
      const publish = () => {
        if (reading) reading.heard = Date.now();
        const partial = scanning || paging;
        if (!started || signal.aborted) return;
        // The list on screen stays until the new one is there.
        if (again && partial) return;
        if (again) replace(rootNode);
        else setRoot(rootNode);
        setLoaded(shown);
        setMore(partial);
        if (!partial) asked = question;
      };
      function add(file: File) {
        append(rootNode, file);
        shown++;
      }
      let begins!: () => void;
      const first = new Promise<void>((done) => {
        begins = done;
      });
      const scan =
        contentFilters &&
        search<string>(
          {
            ...snapshot,
            text: needle,
            lacks: absent || undefined,
            files_only: true,
            changed_only: filters.changed_only,
          },
          signal,
          (paths) => {
            if (!paths.length) return;
            const ask = async () => {
              const { files } = await request<Page>(
                "file_tree",
                { ...snapshot, list_id, ...filters, paths, limit: many },
                signal,
              );
              for (const file of files) add(file);
              publish();
            };
            // An invalid pattern is known after the first page.
            found = Promise.all([found, first]).then(ask);
          },
        )
          .then(async (warning) => {
            await found;
            scanning = false;
            publish();
            if (!signal.aborted) setScanNotice(warning);
          })
          .catch((error) => {
            if (!signal.aborted) {
              scanning = false;
              publish();
              setFailure(String(error));
            }
          });
      const all = () => !Object.values(filters).some(Boolean);
      while (offset !== null && !signal.aborted) {
        let page: Page;
        try {
          page = await request<Page>(
            "file_tree",
            {
              ...snapshot,
              list_id,
              ...filters,
              folders_first,
              navigation,
              // The files of a search are asked for by their names.
              limit: contentFilters ? 1 : all() ? limit : many,
              offset,
              folders: contentFilters ? undefined : untrack(folders),
            },
            signal,
          );
        } catch (error) {
          const field = (["include", "exclude"] as const).find(
            (key) =>
              filters[key] &&
              error instanceof Error &&
              error.message.startsWith(key),
          );
          if (!field) throw error;
          invalid[field] =
            String(error).split("\n").at(-1) ?? "Invalid expression";
          filters[field] = undefined;
          continue;
        }
        if (signal.aborted) return;
        if (!offset) {
          const active =
            Object.values(filters).filter(Boolean).length + contentFilters;
          if (!again) {
            revealed = undefined;
            if (kept.scope !== scope) kept = { scope, toggles: new Map() };
            else if (!filtered()) kept.toggles = toggles();
            setCursor(0);
            // Also when the tree is hidden and cannot scroll.
            place(0);
            setToggles(active ? new Map() : kept.toggles);
          }
          setErrors(invalid);
          setCount(active);
          started = true;
          setTotal(page.unfiltered_total);
          const omitted = page.omitted.head.count + page.omitted.base.count;
          setWarning(
            [
              omitted ? `${omitted} paths omitted` : "",
              page.maybe_changed.count ? "Filtered files may have changed" : "",
              ...page.notices.map((notice) =>
                notice === "RenameLimit" ? "There may be more renames" : notice,
              ),
            ]
              .filter(Boolean)
              .join(" · "),
          );
          const { count, paths } = page.maybe_changed;
          const more = count - paths.length;
          setDoubtful(
            [...paths, ...(more ? [`and ${more} more`] : [])].join("\n"),
          );
        }
        paging = page.next !== null && !contentFilters;
        if (!contentFilters) {
          for (const file of page.files) add(file);
          if (page.folders) {
            rootNode.waits = true;
            fill(rootNode, page.folders);
          }
          shown = page.total;
        }
        publish();
        if (!offset) props.touched(page.touched, !page.unfiltered_total);
        if (!offset && page.first)
          props.first(page.first.path, page.first.changed);
        offset = paging ? page.next : null;
        begins();
      }
      await scan;
    }
    const run = async () => {
      reading = { of, stop, heard: Date.now() };
      try {
        await read();
      } catch (e) {
        if (!signal.aborted) setFailure(String(e));
      }
      if (signal.aborted) return;
      const { next } = reading;
      stop.abort();
      reading = undefined;
      if (next) next();
      else if (!props.defer) caughtUp();
    };
    // Versions can come faster than a large tree is read. The read under way ends
    // first, and the newest one follows. One that has heard nothing for a minute
    // is given up.
    const of = JSON.stringify([question, untrack(() => props.chosen)]);
    if (reading?.of === of && Date.now() - reading.heard < 60_000)
      reading.next = run;
    else {
      reading?.stop.abort();
      run();
    }
    void membership;
  });
  const row = () => flat()[cursor()];
  const key = control(
    {
      tree_open: () => toggle(row()),
      tree_first: () => scroll(0),
      tree_last: () => scroll(flat().length - 1),
      tree_up: () => scroll(Math.max(0, cursor() - 1)),
      tree_down: () => scroll(Math.min(flat().length - 1, cursor() + 1)),
      tree_expand() {
        if (!row().file && !opened(row())) toggle(row());
        else scroll(cursor() + 1);
      },
      tree_collapse() {
        const node = row();
        if (!node.file && opened(node)) return toggle(node);
        let j = cursor() - 1;
        while (j > 0 && flat()[j].depth >= node.depth) j--;
        scroll(j);
      },
    },
    () => !!row(),
  );
  const offset = () => Math.max(0, start() - 4);
  const windowed = createMemo(() =>
    flat().slice(
      offset(),
      start() + Math.min(mostRows, Math.ceil(height() / size()) + 5),
    ),
  );
  const PathField = (of: {
    label: string;
    field: ReturnType<typeof pathField>;
    error?: string;
    ref?: (el: HTMLInputElement) => void;
  }) => (
    <>
      <div class="paths">
        <label>
          {of.label}
          <input
            ref={of.ref}
            aria-invalid={!!of.error}
            placeholder={of.field.regex() ? "\\.ya?ml$" : "*.yaml, docs/"}
            value={of.field.text()}
            onInput={(e) => of.field.setText(e.currentTarget.value)}
          />
        </label>
        <button
          type="button"
          aria-label={`${of.label} by regular expression`}
          title="Regular expression"
          aria-pressed={of.field.regex()}
          onClick={() => of.field.setRegex(!of.field.regex())}
        >
          .*
        </button>
      </div>
      <Show when={of.error}>
        <small role="alert">{of.error}</small>
      </Show>
    </>
  );
  return (
    <section class="files" data-area="file-explorer">
      <div class="cap bar">
        <Heading
          title="Files"
          expanded={expanded()}
          toggle={() => setExpanded(!expanded())}
        >
          <Show when={marks()?.total}>
            {(total) => (
              <span class="readFiles">
                <Count
                  n={marks()?.read.size ?? 0}
                  total={total()}
                  unit="read"
                />
              </span>
            )}
          </Show>
        </Heading>
        <Show when={expanded() && behind() && !more()}>
          <small class="late">Loading…</small>
        </Show>
        <Show when={marks()?.total}>
          <button
            type="button"
            aria-label={props.hidden ? "Show read files" : "Hide read files"}
            title={props.hidden ? "Show read files" : "Hide read files"}
            onClick={props.toggle}
          >
            <Icon name={props.hidden ? "hidden" : "eye"} />
          </button>
        </Show>
        <button
          type="button"
          class="filter"
          ref={filterButton}
          aria-expanded={filtering()}
          onClick={() => showFilter(!filtering())}
        >
          <Icon name={filtering() ? "close" : "filter"} />
          Filter{" "}
          <Show when={count()}>
            <b>{count()}</b>
          </Show>
        </button>
      </div>
      <fieldset
        class="filters"
        aria-label="File filters"
        hidden={!filtering()}
        onKeyDown={(e) => {
          if (closes(e)) {
            e.preventDefault();
            showFilter(false);
          }
        }}
      >
        <PathField
          label="Include"
          field={include}
          error={errors().include}
          ref={(el) => {
            includeField = el;
          }}
        />
        <PathField label="Exclude" field={exclude} error={errors().exclude} />
        <label>
          Contains
          <input
            value={contains()}
            onInput={(e) => setContains(e.currentTarget.value)}
          />
        </label>
        <label title="Doesn’t contain this text">
          Lacks
          <input
            aria-description="Show files that don’t contain this text"
            value={lacks()}
            onInput={(e) => setLacks(e.currentTarget.value)}
          />
        </label>
        <div>
          <Show when={props.comparison}>
            <label>
              <input
                type="checkbox"
                checked={changed()}
                onChange={(e) => setChanged(e.currentTarget.checked)}
              />
              Changed only
            </label>
          </Show>
          <button
            type="button"
            class="btn"
            onClick={() =>
              batch(() => {
                setContains("");
                setLacks("");
                include.set();
                exclude.set();
                setChanged(false);
              })
            }
          >
            Clear
          </button>
        </div>
      </fieldset>
      <Show
        when={expanded() && (filtered() || more() || warning() || failure())}
      >
        <div class="hint" title={doubtful() || undefined}>
          <Show when={!failure()} fallback={failure()}>
            <Show when={filtered() && total()} fallback={`${loaded()} files`}>
              <Count n={loaded()} total={total()} unit="files" />
            </Show>
            {[more() && "Loading…", warning(), scanNotice()]
              .filter(Boolean)
              .map((note) => ` · ${note}`)
              .join("")}
          </Show>
        </div>
      </Show>
      <div
        ref={tree}
        role="tree"
        class="tree"
        aria-label="Files"
        tabindex="0"
        hidden={!expanded()}
        onKeyDown={key}
        aria-activedescendant={`file-${cursor()}`}
        onScroll={scrolled}
      >
        <div
          style={{
            height: `${size() * flat().length}px`,
          }}
        >
          <For each={windowed()}>
            {(node, index) => {
              const row = () => offset() + index();
              const here = () =>
                node.file &&
                (node.path === props.path || node.file.previous === props.path);
              const status = node.file?.status;
              // More pages can add to the same folder.
              const changes = () => root() && node.count;
              const unfolded =
                unfolding !== undefined && node.path.startsWith(unfolding);
              return (
                <button
                  type="button"
                  role="treeitem"
                  tabindex="-1"
                  id={`file-${row()}`}
                  class="file"
                  data-path={node.path}
                  data-status={status}
                  classList={{
                    current: !!here(),
                    read: isRead(node),
                    cursor: row() === cursor(),
                    unfolded,
                  }}
                  aria-level={node.depth + 1}
                  aria-expanded={node.file ? undefined : opened(node)}
                  aria-selected={!!here()}
                  style={{
                    top: `${size() * row()}px`,
                    height: `${size()}px`,
                    "--depth": Math.min(node.depth, 10),
                  }}
                  onClick={() => {
                    tree.focus({ preventScroll: true });
                    setCursor(row());
                    toggle(node);
                  }}
                >
                  <Show when={!node.file}>
                    <Icon name="arrow" />
                  </Show>
                  <svg class="treeIcon" aria-hidden="true">
                    <use href={`#file-icon-${treeIcon(node)}`} />
                  </svg>
                  <span
                    class="cut"
                    onPointerEnter={(e) =>
                      nameTip(e.currentTarget, node.path || props.scope)
                    }
                  >
                    {node.name}
                  </span>
                  <Show when={isRead(node)}>
                    <Icon name="check" label="Read" />
                  </Show>
                  <Show when={node.file?.items.length}>
                    <span role="img" class="dot" aria-label="On reading list" />
                  </Show>
                  <Show when={status}>
                    <b role="img" aria-label={status ?? ""}>
                      {status?.[0]}
                    </b>
                  </Show>
                  <Show when={!node.file && changes()}>
                    <span class="count">{changes()}</span>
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
