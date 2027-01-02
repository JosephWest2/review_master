import {
  batch,
  type Component,
  createEffect,
  createMemo,
  createSignal,
  For,
  Index,
  type JSX,
  Match,
  on,
  onCleanup,
  Show,
  Switch,
} from "solid-js";
import { createStore, reconcile } from "solid-js/store";
import { OwnerError, request } from "./api";
import { shortcutOf } from "./behaviour";
import { ColorField, type Colors } from "./ColorField";
import { shown as shownKey } from "./commands";
import { lightSchemes, overruled, withoutStylesheet } from "./look";
import { ShortcutField } from "./ShortcutField";

export interface Setting {
  key: string;
  label: string;
  group: string;
  section: string;
  control:
    | "switch"
    | "choice"
    | "text"
    | "prose"
    | "css"
    | "number"
    | "list"
    | "json"
    | "color"
    | "font"
    | "shortcut"
    | null;
  description: string;
  aliases: string;
  unit: string;
  accepted:
    | string[]
    | string
    | Colors
    | { font: string; choices: string[] }
    | { minimum: number; maximum: number };
  value: unknown;
  color_hex?: string;
  default: unknown;
  layer: string;
  modified: boolean;
  revision: number;
  separate_reset?: string | null;
  // Values to offer beside a typed one.
  suggestions?: { label: string; value: string[] }[];
  rejected?: {
    scope?: string;
    // Not config.toml.
    file?: string;
    value?: unknown;
    reason: string;
  }[];
  // In use, although config.toml does not say it. Submitting it again writes it.
  kept?: boolean;
  // How many repositories have a value of their own.
  overrides?: number;
  // Removed elsewhere, and kept while it holds unsaved text.
  gone?: boolean;
}

type Change = { key: string; value?: unknown };
type Draft = string | string[];
export type Base = { revision: number };
type Edit = {
  base: Base;
  draft?: Draft;
  pending?: Change;
  error?: string;
  // The change that failed. The person decides whether to send it again.
  refused?: Change;
  conflict?: boolean;
};
const ALL = "All groups";
// What the daemon says about config.toml beside the settings it answers with.
export type FileState = {
  file_error?: string;
  warnings?: { message: string }[];
};
// The group of the colours that go with `viewer.light_scheme`, and its value
// without one.
export const LIGHT = "Light colors";
export const NO_SCHEME = "None";
const MODIFIED = "Modified";
// The setting of another group that a group of colours begins with.
const FIRST: Record<string, string> = {
  Colors: "viewer.color_scheme",
  [LIGHT]: "viewer.light_scheme",
};
// The groups whose settings show in the preview.
export const previewed = ["Appearance", "Colors", LIGHT];

function message(e: unknown) {
  return e instanceof Error ? e.message : String(e);
}

function hint(s: Setting) {
  const a = s.accepted;
  if (s.control === "shortcut") return "";
  if (typeof a === "string") return a === "text" ? "" : `Accepts ${a}.`;
  if (!("minimum" in a)) return "";
  return `Accepts ${a.minimum.toLocaleString()}–${a.maximum.toLocaleString()}${s.unit && ` ${s.unit}`}.`;
}

// A value can be a whole stylesheet or guide.
export function shorten(value: string) {
  const text = value.replace(/\s+/g, " ");
  // A cut can fall inside an emoji, which takes two places.
  const start = text.slice(0, 80).replace(/[\ud800-\udbff]$/, "");
  return text.length > 80 ? `${start}…` : text || "empty";
}

// Whether the browser drops all of a stylesheet's text.
function unreadable(css: string) {
  const sheet = new CSSStyleSheet();
  sheet.replaceSync(css);
  return !!css.trim() && !sheet.cssRules.length;
}

// "changes_only" reads "Changes only".
export function words(value: string) {
  const text = value.replaceAll("_", " ");
  return text.charAt(0).toUpperCase() + text.slice(1);
}

// The options of a menu by their heading. Only color schemes have one. Those that the
// setting is for come first.
function kinds(s: Setting): [string, string[]][] {
  const options = s.accepted as string[];
  if (!Object.values(FIRST).includes(s.key)) return [["", options]];
  const names = lightSchemes();
  const light = options.filter((name) => names.includes(name));
  const dark = options.filter((name) => ![NO_SCHEME, ...light].includes(name));
  const both: [string, string[]][] = [
    ["Dark", dark],
    ["Light", light],
  ];
  return s.key === FIRST[LIGHT] ? [["", [NO_SCHEME]], ...both.reverse()] : both;
}

// The registry names an option as it is stored, for agents. Its menu has words.
function described(s: Setting) {
  const options: unknown[] = Array.isArray(s.accepted) ? s.accepted : [];
  // The group says this once.
  if (s.description === "Applies in the reader.") return "";
  return s.description.replace(/\w+_\w+/g, (name) =>
    options.includes(name) ? `“${words(name)}”` : name,
  );
}

// Hands the focus to the field of a row, or to the search field.
function leave(from: HTMLElement) {
  const field = (area: string) =>
    from
      .closest(area)
      ?.querySelector<HTMLElement>("input, select, textarea, .shortcut button");
  // The reader can have scrolled on since.
  (field("fieldset") ?? field("dialog"))?.focus({ preventScroll: true });
}

// What has the focus can go away, such as a button that did its work or a row
// that was removed elsewhere.
function keepFocus(el: HTMLElement) {
  let last: HTMLElement | undefined;
  let row: HTMLElement | null = null;
  el.addEventListener("focusin", (e) => {
    last = e.target as HTMLElement;
    row = last.closest("fieldset");
  });
  const watch = new MutationObserver(() => {
    if (last && !last.isConnected && document.activeElement === document.body)
      leave(row?.isConnected ? row : el);
  });
  watch.observe(el, { childList: true, subtree: true });
  onCleanup(() => watch.disconnect());
}

// A one-line field that can hold line breaks, which an input would drop.
// Enter submits it, as it does an input.
export const line = {
  rows: 1,
  class: "line",
  onKeyDown(e: KeyboardEvent & { currentTarget: HTMLTextAreaElement }) {
    if (e.key !== "Enter" || e.shiftKey || e.isComposing) return;
    e.preventDefault();
    e.currentTarget.blur();
    e.currentTarget.focus();
  },
};

export function settingsWindow(
  Preview: Component,
  // Tells outside this window what is not saved, until the list here shows it.
  notSaved: (text: string, keys: string[]) => void,
  takeDown: (settled: (keys: string[]) => boolean) => void,
) {
  const [all, setAll] = createStore<Setting[]>([]);
  const [edits, setEdits] = createSignal<Record<string, Edit>>({});
  const [error, setError] = createSignal("");
  // The lines of config.toml that have no effect, also while this is closed.
  const [ignored, setIgnored] = createSignal<string[]>([]);
  const [refusedFile, setRefusedFile] = createSignal(false);
  function heard(state: FileState) {
    setIgnored((state.warnings ?? []).map((w) => w.message));
    setRefusedFile(!!state.file_error);
  }
  const fileWarning = () => {
    if (refusedFile()) return "config.toml cannot be used";
    if (ignored().length) return "Part of config.toml has no effect";
  };
  const [query, setQuery] = createSignal("");
  // The setting being typed in. Its text is not an edit until it is submitted.
  const [typingIn, setTypingIn] = createSignal("");
  const [selected, setSelected] = createSignal("Appearance");
  // The error of a refused reset. Its Retry would only read the settings, and to
  // reset them then could undo a later change. The reset button is still there.
  const [notReset, setNotReset] = createSignal("");
  const fail = (e: unknown) => setError(message(e));
  let open = false;
  let version = 0;
  let latest = Promise.resolve(false);
  function refresh() {
    if (open) latest = load(++version);
    return open ? latest : Promise.resolve(false);
  }
  // Whether the list is current. A load that a newer one overtook waits for it.
  async function load(id: number): Promise<boolean> {
    const find = (input = {}) =>
      request<{ settings: Setting[] } & FileState>("find_settings", input);
    try {
      const data = await find();
      // One without a field is listed while the file has a value to correct.
      let rows = data.settings.filter((s) => s.control || s.rejected);
      const found = new Set(rows.map((s) => s.key));
      const lost = [typingIn(), ...Object.keys(edits())].filter(
        (key, i, keys) => key && !found.has(key) && keys.indexOf(key) === i,
      );
      if (lost.length) {
        const { settings } = await find({ keys: lost });
        rows = [...rows, ...settings.map((s) => ({ ...s, gone: true }))];
        // The daemon's order, so that the field being edited stays in place.
        rows.sort((a, b) => (a.key < b.key ? -1 : 1));
      }
      if (id !== version) return open && latest;
      setAll(reconcile(rows, { key: "key" }));
      // The other writer can choose the same value after the conflict too.
      for (const [key, { conflict, refused }] of Object.entries(edits()))
        if (conflict && refused && isSaved([refused], rows)) discard(key);
      // No row shows that several settings were not reset.
      const changed = new Set(
        rows.filter((s) => s.layer !== "default").map((s) => s.key),
      );
      takeDown(
        (keys) => keys.length === 1 || !keys.some((key) => changed.has(key)),
      );
      setError(data.file_error ?? "");
      heard(data);
      return true;
    } catch (e) {
      if (id !== version) return open && latest;
      setError(`Cannot refresh settings. ${message(e)}`);
      return false;
    }
  }

  const byKey = createMemo(() => new Map(all.map((s) => [s.key, s])));
  // Without a light scheme its colours do nothing, so they would only double
  // the list. One that is set can still be found and reset, and then stays until
  // Settings closes. So can one whose value in config.toml is refused.
  const setLight = createMemo<Set<string>>((last) => {
    const now = all.filter(
      (s) => s.group === LIGHT && (s.modified || s.rejected),
    );
    return new Set(all.length ? [...last, ...now.map((s) => s.key)] : []);
  }, new Set());
  const idle = (s: Setting) =>
    s.group === LIGHT &&
    !setLight().has(s.key) &&
    byKey().get("viewer.light_scheme")?.value === NO_SCHEME;
  const shown = createMemo(() =>
    all.filter(
      (s) => !(s.gone || idle(s)) || edits()[s.key] || typingIn() === s.key,
    ),
  );
  // The colours of a person's own on top of the scheme that a setting chooses.
  const ownColors = ({ key, value }: Setting) => {
    const group =
      key === "viewer.color_scheme"
        ? "Colors"
        : key === "viewer.light_scheme" && value !== NO_SCHEME && LIGHT;
    if (!group) return [];
    return all.filter(
      (s) => s.group === group && s.control === "color" && s.modified,
    );
  };
  // The keys of each command, with the changes still being saved. A change
  // without a value is a reset.
  const bound = createMemo(
    () =>
      new Map(
        all.flatMap((s) => {
          const id = shortcutOf(s.key);
          const { pending } = edits()[s.key] ?? {};
          const keys = pending ? (pending.value ?? s.default) : s.value;
          return id ? [[id, [...(keys as string[])]]] : [];
        }),
      ),
  );
  const failed = () => shown().filter((s) => edits()[s.key]?.error);
  function report(key: string, label: string, error: string) {
    notSaved(`${label} was not saved. ${error}`, [key]);
  }
  function discard(key: string) {
    const next = { ...edits() };
    delete next[key];
    setEdits(next);
  }
  // Another writer can have made the same changes. Edits that followed them
  // then go on from there.
  function isSaved(changes: Change[], rows: Setting[]) {
    const saved = changes.flatMap(
      ({ key, value }) =>
        rows.find(
          (s) =>
            s.key === key &&
            (value === undefined
              ? s.layer === "default"
              : JSON.stringify(s.value) === JSON.stringify(value)),
        ) ?? [],
    );
    if (saved.length < changes.length) return false;
    for (const { key, revision } of saved) {
      const edit = edits()[key];
      if (edit) edit.base.revision = revision;
    }
    return true;
  }
  // A closed window has no list to compare with, so the settings are read.
  async function areSaved(changes: Change[]) {
    try {
      const rows = (await refresh())
        ? all
        : (
            await request<{ settings: Setting[] }>("find_settings", {
              keys: changes.map((c) => c.key),
            })
          ).settings;
      return isSaved(changes, rows);
    } catch {
      return false;
    }
  }
  // Consecutive edits share their starting revision. Only a change that this
  // window asked for advances it, never another one from outside.
  let writes = Promise.resolve();
  // What another row gives cannot be sent again from this one. The clash there
  // still offers it, with the keys as they are by then.
  function save(changes: Change[], draft?: Draft, base?: Base, given?: string) {
    const submitted = { ...edits() };
    let label = "";
    for (const change of changes) {
      const s = byKey().get(change.key);
      if (!s) return;
      label = s.label;
      submitted[s.key] = {
        base: base ?? { revision: s.revision },
        pending: change,
        draft,
      };
    }
    setEdits(submitted);
    writes = writes.then(async () => {
      const [first] = changes;
      if (changes.length === 1 && edits()[first.key]?.pending !== first) return;
      let failure: Edit | undefined;
      try {
        const result = await request<{
          id: number;
          changes: { key: string; new: unknown; after: unknown }[];
        }>("change_settings", {
          changes: changes.map((c) => ({
            ...c,
            if_revision: submitted[c.key].base.revision,
          })),
        });
        for (const { key, new: saved, after } of result.changes) {
          if (submitted[key]) submitted[key].base.revision = result.id;
          // Show what was saved even when the refresh below fails.
          setAll(
            (s) => s.key === key && s.revision < result.id,
            (s) => ({
              value: after,
              color_hex: undefined,
              modified: JSON.stringify(after) !== JSON.stringify(s.default),
              layer: saved === null ? "default" : "user",
              revision: result.id,
            }),
          );
        }
        await refresh();
      } catch (e) {
        const conflict = e instanceof OwnerError && e.status === 409;
        if (conflict && (await areSaved(changes))) {
          // Nothing is left to save.
        } else if (changes.length > 1) {
          const text = `Settings were not reset. ${message(e)}`;
          setError(text);
          setNotReset(all.length ? text : "");
          if (!all.length)
            notSaved(
              text,
              changes.map((c) => c.key),
            );
        } else
          failure = {
            base: submitted[first.key].base,
            draft,
            error: given ? `${given} ${message(e)}` : message(e),
            refused: given ? undefined : first,
            conflict,
          };
      }
      const next = { ...edits() };
      for (const { key } of changes) {
        if (next[key] !== submitted[key]) continue;
        if (failure) {
          next[key] = failure;
          if (!all.length) report(key, label, failure.error ?? "");
        } else delete next[key];
      }
      setEdits(next);
    });
  }

  function Reset(props: {
    rows: Setting[];
    label: string;
    // Names the setting, for a label that repeats on every row.
    name?: string;
    always?: boolean;
    before?: () => void;
  }) {
    const rows = () =>
      props.rows.filter((s) => props.name || !s.separate_reset);
    const note = () =>
      !props.name && props.rows.find((s) => s.separate_reset)?.separate_reset;
    const id = `reset-${props.label.replaceAll(" ", "-")}`;
    const needed = () =>
      rows().some((s) => s.layer !== "default" || edits()[s.key]?.error);
    function reset(button: HTMLElement) {
      props.before?.();
      const next = { ...edits() };
      for (const s of rows()) delete next[s.key];
      setEdits(next);
      const changes = rows()
        .filter((s) => s.layer !== "default")
        .map(({ key }) => ({ key }));
      if (changes.length) save(changes);
      leave(button);
    }
    return (
      <Show when={props.always || needed()}>
        <button
          type="button"
          class={props.name ? "link" : "btn"}
          aria-label={props.name}
          aria-describedby={note() ? id : undefined}
          disabled={!needed() || rows().some((s) => edits()[s.key]?.pending)}
          onClick={(e) => reset(e.currentTarget)}
        >
          {props.label}
        </button>
        <Show when={note()}>
          <small id={id}>{note()}</small>
        </Show>
      </Show>
    );
  }

  function Field(s: Setting) {
    // Only a change replaces a submitted edit. Typing and undoing it
    // leaves the pending save or its eventual error intact.
    const [typing, setTyping] = createSignal<Edit>();
    const edit = createMemo(() => typing() ?? edits()[s.key]);
    const base = () => edit()?.base ?? { revision: s.revision };
    const value = createMemo(() => {
      const pending = edit()?.pending ?? edit()?.refused;
      return pending ? (pending.value ?? s.default) : s.value;
    });
    // The keys of a command before the last change made in this row, until its
    // clashes are settled.
    const [before, setBefore] = createSignal<string[]>();
    function remember() {
      // The settings store changes its arrays in place.
      if (shortcutOf(s.key)) setBefore([...(s.value as string[])]);
    }
    const colors = s.accepted as Colors;
    const property =
      s.control === "color"
        ? colors.property
        : s.key.replace("viewer.", "").replaceAll("_", "-");
    const follow =
      s.control === "color" &&
      (colors.follows ? "Follow line" : "Follow scheme");
    // Submitted text is an edit from here on, so that its outcome shows even
    // while the field keeps focus.
    function submitted() {
      setTyping();
      if (typingIn() === s.key) setTypingIn("");
    }
    function change(value: unknown, draft?: Draft, from = base()) {
      save([{ key: s.key, value }], draft, from);
      submitted();
    }
    const draft = () => edit()?.draft as string | undefined;
    function setDraft(draft: Draft) {
      setTyping({ base: base(), draft });
      setTypingIn(s.key);
    }
    const description = `hint-${s.key}`;
    const range = s.accepted as { minimum: number; maximum: number };
    const list = () => (edit()?.draft ?? value()) as string[];
    const [adding, setAdding] = createSignal(false);
    const same = (value: unknown) => (item: { value: unknown }) =>
      JSON.stringify(item.value) === JSON.stringify(value);
    // Chosen to type a value, until one is saved.
    const [typed, setTyped] = createSignal(false);
    createEffect(
      on(
        () => JSON.stringify(value()),
        () => setTyped(false),
        { defer: true },
      ),
    );
    const suggested = createMemo(() =>
      typed() || edit()?.draft
        ? -1
        : (s.suggestions?.findIndex(same(value())) ?? -1),
    );
    function suggest(select: HTMLSelectElement) {
      const item = s.suggestions?.[select.selectedIndex];
      batch(() => {
        setTyped(!item);
        setAdding(!item && !list().length);
        if (item && (edit() || !same(value())(item))) change(item.value);
      });
    }
    const fonts = () => (s.accepted as { choices: string[] }).choices;
    const otherFont = () =>
      typed() || !!edit()?.draft || !fonts().includes(String(value()));
    const attributes = {
      "aria-label": s.label,
      "aria-describedby": description,
    };
    function retry() {
      const current = edit();
      if (current?.refused) save([current.refused], current.draft);
    }
    function commit(field: HTMLInputElement | HTMLTextAreaElement) {
      // The browser also reports text that an arrow key already submitted.
      if (!typing()) return;
      try {
        const parsed =
          s.control === "number"
            ? number(field.value)
            : s.control === "json"
              ? object(field.value)
              : field.value;
        change(parsed, field.value);
      } catch (e) {
        setEdits({
          ...edits(),
          [s.key]: { base: base(), draft: field.value, error: message(e) },
        });
        submitted();
      }
    }
    // The parser's own message quotes the input, which can hold a secret.
    function object(text: string) {
      let parsed = null;
      try {
        parsed = JSON.parse(text);
      } catch {}
      if (parsed === null) throw Error("Enter a valid JSON object.");
      return parsed;
    }
    const whole = (text: string) =>
      /^[+-]?\d+$/.test(text.trim()) ? Number(text) : Number.NaN;
    function number(text: string) {
      const n = whole(text);
      if (!(n >= range.minimum && n <= range.maximum))
        throw Error(
          `Enter a whole number from ${range.minimum} to ${range.maximum}.`,
        );
      return n;
    }
    // The arrows edit a number here, as in the browser's own number field.
    function step(e: KeyboardEvent & { currentTarget: HTMLInputElement }) {
      const by = { ArrowUp: 1, ArrowDown: -1 }[e.key];
      const n = whole(e.currentTarget.value);
      if (!by || e.isComposing || Number.isNaN(n)) return;
      e.preventDefault();
      // Submit what was typed first. The browser would otherwise compare the
      // next text with what the field held before it, and report no change.
      if (typing()) {
        e.currentTarget.blur();
        e.currentTarget.focus();
      }
      const next = Math.min(range.maximum, Math.max(range.minimum, n + by));
      change(next, String(next));
    }
    return (
      <fieldset
        class="setting"
        classList={{
          wide:
            !s.suggestions &&
            ["prose", "css", "json", "list"].includes(s.control ?? ""),
        }}
        onFocusOut={(e) => {
          // The browser reports no change of a text that is typed again.
          if (s.kept && typing() && e.target instanceof HTMLTextAreaElement)
            commit(e.target);
          submitted();
        }}
      >
        <legend>{s.label}</legend>
        <div class="about">
          <div class="name">
            <strong aria-hidden="true">{s.label}</strong>
            <Show when={s.modified}>
              <span class="modified">Modified</span>
            </Show>
            <Reset
              rows={[s]}
              label={follow || "Reset"}
              name={follow ? `${follow} for ${s.label}` : `Reset ${s.label}`}
              before={remember}
            />
          </div>
          <div id={description}>
            {described(s)} {hint(s)}
            <Show when={s.overrides}>
              {(count) => (
                <div>
                  {count() === 1
                    ? "1 repository overrides this."
                    : `${count()} repositories override this.`}
                </div>
              )}
            </Show>
            <For each={s.rejected}>
              {(issue) => (
                <div class="warning">
                  {issue.file
                    ? `Cannot read ${issue.file}. The last text is in use.`
                    : `config.toml ${issue.scope} · Rejected ${JSON.stringify(issue.value)}.`}{" "}
                  {issue.reason}
                </div>
              )}
            </For>
            <Show when={overruled(`--${property}`)}>
              <div>
                This is set by{" "}
                <button
                  type="button"
                  class="link"
                  onClick={() => setQuery("viewer.stylesheet")}
                >
                  Your own CSS
                </button>
              </div>
            </Show>
            <Show when={ownColors(s).length}>
              {(count) => (
                <div>
                  {count() === 1
                    ? "1 color of your own is on top."
                    : `${count()} colors of your own are on top.`}{" "}
                  <Reset
                    rows={ownColors(s)}
                    label="Follow scheme"
                    name={`Follow scheme for all ${ownColors(s)[0]?.group.toLowerCase()}`}
                  />
                </div>
              )}
            </Show>
            <Show when={s.control === "css" && withoutStylesheet}>
              <div>
                This window was opened without your CSS. Open Review Master
                again to apply it.
              </div>
            </Show>
            <Show when={s.control === "css" && unreadable(String(value()))}>
              <div class="warning">
                The browser found no rules in this text, so it changes nothing.
              </div>
            </Show>
            <Show when={edit()?.error}>
              <div class="warning" role="alert">
                {edit()?.error}
                <Show when={edit()?.refused}>
                  {" "}
                  Current value: {shorten(JSON.stringify(s.value))}
                </Show>
                <div class="flex">
                  <button
                    type="button"
                    class="btn"
                    onClick={() => discard(s.key)}
                  >
                    Use current
                  </button>
                  <Show when={edit()?.refused}>
                    <button type="button" class="btn" onClick={retry}>
                      {edit()?.conflict ? "Use mine" : "Retry"}
                    </button>
                  </Show>
                </div>
              </div>
            </Show>
          </div>
        </div>
        <Switch>
          <Match when={s.control === "switch"}>
            <label class="switch">
              <input
                {...attributes}
                type="checkbox"
                checked={value() === true}
                onChange={(e) => change(e.currentTarget.checked)}
              />
              {value() ? "On" : "Off"}
            </label>
          </Match>
          <Match when={s.control === "choice"}>
            <select
              {...attributes}
              onChange={(e) => change(e.currentTarget.value)}
            >
              <For each={kinds(s)}>
                {([name, options]) => {
                  const list = (
                    <For each={options}>
                      {(option) => (
                        <option value={option} selected={value() === option}>
                          {words(option)}
                        </option>
                      )}
                    </For>
                  );
                  return name ? <optgroup label={name}>{list}</optgroup> : list;
                }}
              </For>
            </select>
          </Match>
          <Match when={s.control === "number"}>
            <div class="amount" data-unit={s.unit}>
              <input
                {...attributes}
                type="text"
                inputmode="numeric"
                role="spinbutton"
                aria-valuemin={range.minimum}
                aria-valuemax={range.maximum}
                aria-valuenow={Number(value())}
                aria-invalid={!!edit()?.error}
                value={draft() ?? String(value())}
                onInput={(e) => setDraft(e.currentTarget.value)}
                onChange={(e) => commit(e.currentTarget)}
                onKeyDown={step}
              />
            </div>
          </Match>
          <Match when={s.control === "font"}>
            <div class="settingList">
              <select
                {...attributes}
                onChange={(e) => {
                  const { value: name } = e.currentTarget;
                  setTyped(!name);
                  if (name) change(name);
                }}
              >
                <For each={fonts()}>
                  {(name) => (
                    <option selected={!otherFont() && value() === name}>
                      {name}
                    </option>
                  )}
                </For>
                <option value="" selected={otherFont()}>
                  Another font
                </option>
              </select>
              <Show when={otherFont()}>
                <textarea
                  {...attributes}
                  {...line}
                  aria-label={`${s.label} name`}
                  placeholder="Name of an installed font"
                  aria-invalid={!!edit()?.error}
                  value={
                    draft() ??
                    (fonts().includes(String(value())) ? "" : String(value()))
                  }
                  onInput={(e) => setDraft(e.currentTarget.value)}
                  onChange={(e) => commit(e.currentTarget)}
                />
              </Show>
            </div>
          </Match>
          <Match when={s.control === "text"}>
            <textarea
              {...attributes}
              {...line}
              aria-invalid={!!edit()?.error}
              value={draft() ?? String(value())}
              onInput={(e) => setDraft(e.currentTarget.value)}
              onChange={(e) => commit(e.currentTarget)}
            />
          </Match>
          <Match when={s.control === "list"}>
            <div class="settingList">
              <Show when={s.suggestions}>
                <select
                  {...attributes}
                  onChange={(e) => suggest(e.currentTarget)}
                >
                  <For each={s.suggestions}>
                    {(item, i) => (
                      <option selected={suggested() === i()}>
                        {item.label}
                      </option>
                    )}
                  </For>
                  <option selected={suggested() < 0}>Typed command</option>
                </select>
              </Show>
              <Show when={suggested() < 0}>
                <Index each={adding() ? [...list(), ""] : list()}>
                  {(item, i) => (
                    <div class="flex">
                      <textarea
                        {...line}
                        aria-label={`${s.label} ${i + 1}`}
                        aria-describedby={description}
                        value={item()}
                        onInput={(e) => {
                          const items = [...list()];
                          items[i] = e.currentTarget.value;
                          batch(() => {
                            setDraft(items);
                            setAdding(false);
                          });
                        }}
                        onChange={() => change(list(), list())}
                      />
                      <button
                        type="button"
                        class="btn"
                        aria-label={`Remove ${s.label} ${i + 1}`}
                        onClick={() => {
                          if (i === list().length) return setAdding(false);
                          const items = list().filter((_, j) => j !== i);
                          change(items, items);
                        }}
                      >
                        Remove
                      </button>
                    </div>
                  )}
                </Index>
                <button
                  type="button"
                  class="btn"
                  aria-label={`Add item to ${s.label}`}
                  disabled={adding()}
                  onClick={(e) => {
                    setAdding(true);
                    e.currentTarget.parentElement
                      ?.querySelector<HTMLElement>("div:last-of-type textarea")
                      ?.focus();
                  }}
                >
                  Add item
                </button>
              </Show>
            </div>
          </Match>
          <Match when={shortcutOf(s.key)}>
            {(id) => (
              <ShortcutField
                id={id()}
                setting={s}
                // Most have nothing to say but where they apply.
                description={
                  described(s) ||
                  s.overrides ||
                  s.rejected?.length ||
                  edit()?.error
                    ? description
                    : undefined
                }
                value={list()}
                base={base()}
                before={before()}
                setBefore={setBefore}
                save={(value, base) => {
                  remember();
                  change(value, undefined, base);
                }}
                keys={(id) => bound().get(id) ?? []}
                give={(id, value, failed) =>
                  save(
                    [{ key: `shortcuts.${id}`, value }],
                    undefined,
                    undefined,
                    failed,
                  )
                }
                saving={(id) => !!edits()[`shortcuts.${id}`]?.pending}
                unsaved={(id) => !!edits()[`shortcuts.${id}`]?.refused}
              />
            )}
          </Match>
          <Match when={s.control === "color"}>
            <ColorField
              setting={s}
              description={description}
              invalid={!!edit()?.error}
              value={draft() ?? String(value())}
              edit={setDraft}
              line={colors.follows ? byKey().get(colors.follows) : undefined}
              save={change}
            />
          </Match>
          <Match when={["prose", "css", "json"].includes(s.control ?? "")}>
            <textarea
              class={s.control ?? undefined}
              spellcheck={s.control === "css" ? false : undefined}
              aria-invalid={!!edit()?.error}
              {...attributes}
              value={
                draft() ??
                (s.control === "json"
                  ? JSON.stringify(value(), null, 2)
                  : String(value()))
              }
              onInput={(e) => setDraft(e.currentTarget.value)}
              onChange={(e) => commit(e.currentTarget)}
            />
          </Match>
        </Switch>
      </fieldset>
    );
  }

  function Controls(props: { first: boolean; children?: JSX.Element }) {
    let main!: HTMLDivElement;
    open = true;
    // The settings arrive above a heading that already has the focus.
    void refresh().then(() => {
      const heading = main.querySelector("[data-first]");
      if (heading === document.activeElement) heading?.scrollIntoView();
    });
    onCleanup(() => {
      open = false;
      for (const s of failed())
        report(s.key, s.label, edits()[s.key].error ?? "");
      version++;
      setAll([]);
      setQuery("");
      setSelected("Appearance");
      setTypingIn("");
    });
    // While searching, one group's matches or all of them.
    const [within, setWithin] = createSignal(ALL);
    const search = createMemo(() =>
      query().toLowerCase().trim().split(/\s+/).filter(Boolean),
    );
    const searching = () => search().length > 0;
    createEffect(on(query, () => setWithin(ALL)));
    const groups = createMemo(() =>
      [
        ...new Set([
          ...shown().map((s) => s.group),
          ...(searching() || !all.length ? [] : Object.keys(FIRST)),
        ]),
      ].sort(),
    );
    // Only another group scrolls to the top, not a list that was read again.
    const group = createMemo(() => {
      if (searching()) return within();
      return [MODIFIED, ...groups()].includes(selected())
        ? selected()
        : groups()[0];
    });
    createEffect(on([query, group], () => main.scrollTo(0, 0)));
    function choose(name: string) {
      if (searching()) setWithin(name);
      if (name !== ALL) setSelected(name);
    }
    const keysOf = (s: Setting) =>
      s.control === "shortcut"
        ? (s.value as string[]).flatMap((key) => [key, shownKey(key)])
        : [];
    type Found = { key: string; rows: Setting[] };
    const found = createMemo<Found>((last) => {
      const key = query().trim();
      // A change can take away what the search found. The row stays, so that
      // its error or clash can be settled.
      const stays = (s: Setting) => last?.key === key && last.rows.includes(s);
      // One character finds the commands on exactly that key.
      const exact = shown().filter((s) => stays(s) || keysOf(s).includes(key));
      if (key.length === 1 && exact.length) return { key, rows: exact };
      const rows = shown().filter((s) => {
        const text = [
          s.key,
          s.group,
          s.section,
          s.label,
          s.description,
          s.aliases,
          ...keysOf(s),
        ]
          .join(" ")
          .toLowerCase();
        return (
          stays(s) ||
          search().every((word) =>
            text.includes(word.replace(/(?<=\w)\+(?=.)/g, "-")),
          )
        );
      });
      return { key, rows };
    });
    const matches = () => found().rows;
    const first = (name: string) =>
      searching() ? undefined : byKey().get(FIRST[name] ?? "");
    const count = (name: string) =>
      name === ALL
        ? matches().length
        : matches().filter((s) =>
            name === MODIFIED ? s.modified : s.group === name,
          ).length + (first(name) ? 1 : 0);
    const choices = createMemo(() => [
      ...(searching() ? [ALL] : []),
      MODIFIED,
      ...groups(),
    ]);
    const listed = createMemo<{ name: string; rows: Setting[] }>((last) => {
      const name = group();
      if (name === ALL) return { name, rows: matches() };
      // One that is reset there stays until another group is chosen.
      const stays = (s: Setting) =>
        last?.name === name && last.rows.includes(s);
      const rows = matches().filter((s) =>
        name === MODIFIED ? s.modified || stays(s) : s.group === name,
      );
      return { name, rows };
    });
    const results = () => listed().rows;
    const names = (rows: Setting[], key: "group" | "section") =>
      [...new Set(rows.map((s) => s[key]))].sort();
    return (
      <>
        <div class="settingsSide">
          <input
            type="search"
            aria-label="Search settings"
            placeholder="Search settings"
            data-first={props.first ? "" : undefined}
            value={query()}
            onInput={(e) => setQuery(e.currentTarget.value)}
          />
          <fieldset class="settingsGroups">
            <legend>Settings group</legend>
            <For each={choices()}>
              {(name) => (
                <label class="pressable">
                  <input
                    type="radio"
                    name="settings-group"
                    checked={name === group()}
                    disabled={!count(name)}
                    onChange={() => choose(name)}
                  />
                  <span>{name}</span> <small>{count(name)}</small>
                </label>
              )}
            </For>
          </fieldset>
          <select
            aria-label="Settings group"
            onChange={(e) => choose(e.currentTarget.value)}
          >
            <For each={choices()}>
              {(name) => (
                <option
                  value={name}
                  selected={name === group()}
                  disabled={!count(name)}
                >
                  {name} ({count(name)})
                </option>
              )}
            </For>
          </select>
          <Reset always rows={all} label="Reset all settings" />
        </div>
        <div class="settingsMain" ref={keepFocus}>
          <div class="settingsNotes">
            <Show when={error()}>
              <div class="warning" role="alert">
                {error()}{" "}
                <Show when={error() !== notReset()}>
                  <button type="button" class="link" onClick={refresh}>
                    Retry
                  </button>
                </Show>
              </div>
            </Show>
            <Show when={ignored().length}>
              <div class="warning" role="status">
                <For each={ignored()}>{(line) => <div>{line}</div>}</For>
                <For each={all.filter((s) => s.rejected)}>
                  {(s) => (
                    <button
                      type="button"
                      class="link"
                      onClick={() => setQuery(s.key)}
                    >
                      {s.key}
                    </button>
                  )}
                </For>
              </div>
            </Show>
            <div role="status">
              <Show when={failed().length}>
                <div class="warning">
                  Not saved:{" "}
                  <For each={failed()}>
                    {(s) => (
                      <button
                        type="button"
                        class="link"
                        onClick={(e) => {
                          leave(e.currentTarget);
                          setQuery(s.key);
                        }}
                      >
                        {s.label}
                      </button>
                    )}
                  </For>
                </div>
              </Show>
            </div>
          </div>
          <div class="settings" ref={main}>
            <div role="status">
              <Show when={searching()}>
                {results().length} matching{" "}
                {results().length === 1 ? "setting" : "settings"}
              </Show>
            </div>
            {/* The sample stays in sight as long as the settings do. */}
            <div>
              <Show
                when={
                  first(group()) ||
                  results().some((s) => previewed.includes(s.group))
                }
              >
                <Preview />
              </Show>
              <For
                each={first(group()) ? [group()] : names(results(), "group")}
              >
                {(name) => {
                  const rows = createMemo(() =>
                    results().filter((s) => s.group === name),
                  );
                  return (
                    <section aria-label={name}>
                      <div class="settingsHead">
                        <h2>{name}</h2>
                        <Reset
                          rows={all.filter((s) => s.group === name)}
                          label={`Reset ${name.toLowerCase()}`}
                        />
                      </div>
                      <Show when={name === "Shortcuts"}>
                        <p>
                          A shortcut applies in the reader unless it says
                          otherwise.
                        </p>
                      </Show>
                      <Show when={name === "Assistant"}>
                        <p>
                          The assistant is not built yet, so nothing uses these
                          settings.
                        </p>
                      </Show>
                      <Show when={first(name)} keyed>
                        {Field}
                      </Show>
                      <For each={names(rows(), "section")}>
                        {(section) => (
                          <>
                            <Show when={section}>
                              <h3>{section}</h3>
                            </Show>
                            <For
                              each={rows().filter((s) => s.section === section)}
                            >
                              {Field}
                            </For>
                          </>
                        )}
                      </For>
                    </section>
                  );
                }}
              </For>
            </div>
            <Show
              when={search().every((word) =>
                "rubric and policy".includes(word),
              )}
            >
              {props.children}
            </Show>
          </div>
        </div>
      </>
    );
  }
  return {
    Controls,
    refresh,
    heard,
    fileWarning,
    fail,
    find: setQuery,
    choose: setSelected,
    // Settles once the changes made so far are saved or refused.
    saved: () => writes,
  };
}
