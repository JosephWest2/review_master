import {
  batch,
  type Component,
  createMemo,
  createSignal,
  For,
  Index,
  Match,
  onCleanup,
  Show,
  Switch,
} from "solid-js";
import { createStore, reconcile } from "solid-js/store";
import { OwnerError, request } from "./api";
import { ColorField, type Colors } from "./ColorField";

export interface Setting {
  key: string;
  label: string;
  group: string;
  control:
    | "switch"
    | "choice"
    | "text"
    | "number"
    | "list"
    | "json"
    | "color"
    | null;
  description: string;
  aliases: string;
  unit: string;
  accepted: string[] | string | Colors | { minimum: number; maximum: number };
  value: unknown;
  color_hex?: string;
  default: unknown;
  layer: string;
  modified: boolean;
  revision: number;
  separate_reset?: string | null;
  rejected?: { scope: string; value: unknown }[];
}

type Change = { key: string; value?: unknown };
type Draft = string | string[];
type Edit = {
  base: { revision: number };
  draft?: Draft;
  pending?: Change;
  error?: string;
  conflict?: Change;
};

function message(e: unknown) {
  return e instanceof Error ? e.message : String(e);
}

function hint(s: Setting) {
  const a = s.accepted;
  if (Array.isArray(a)) return a.join(", ");
  if (typeof a === "string") return a;
  if ("color" in a) return `${a.choices.join(", ")} or a ${a.color}`;
  return `${a.minimum}–${a.maximum} ${s.unit}`;
}

export function settingsWindow(Preview: Component) {
  const [all, setAll] = createStore<Setting[]>([]);
  const [edits, setEdits] = createSignal<Record<string, Edit>>({});
  const [error, setError] = createSignal("");
  const fail = (e: unknown) => setError(message(e));
  let open = false;
  let version = 0;
  async function refresh() {
    if (!open) return;
    const id = ++version;
    try {
      const data = await request<{ settings: Setting[]; file_error?: string }>(
        "find_settings",
      );
      if (id !== version) return;
      setAll(
        reconcile(
          data.settings.filter((s) => s.control),
          { key: "key" },
        ),
      );
      setError(data.file_error ?? "");
    } catch (e) {
      if (id === version) fail(e);
    }
  }

  const byKey = createMemo(() => new Map(all.map((s) => [s.key, s])));
  const baseFor = (s: Setting) =>
    edits()[s.key]?.base ?? { revision: s.revision };
  function discard(key: string) {
    const next = { ...edits() };
    delete next[key];
    setEdits(next);
  }
  // Consecutive edits share their starting revision. Only a successful
  // write from this window advances it, never a refresh from outside.
  let writes = Promise.resolve();
  function save(changes: Change[], draft?: Draft) {
    const submitted = { ...edits() };
    for (const change of changes) {
      const s = byKey().get(change.key);
      if (!s) return;
      submitted[s.key] = { base: baseFor(s), pending: change, draft };
    }
    setEdits(submitted);
    writes = writes.then(async () => {
      const [first] = changes;
      if (changes.length === 1 && edits()[first.key]?.pending !== first) return;
      let failure: Edit | undefined;
      try {
        const result = await request<{ id: number; changes: Change[] }>(
          "change_settings",
          {
            changes: changes.map((c) => ({
              ...c,
              if_revision: submitted[c.key].base.revision,
            })),
          },
        );
        for (const { key } of result.changes) {
          if (submitted[key]) submitted[key].base.revision = result.id;
        }
        await refresh();
      } catch (e) {
        const conflict = e instanceof OwnerError && e.status === 409;
        if (conflict) await refresh();
        if (changes.length > 1) fail(e);
        else
          failure = {
            base: submitted[first.key].base,
            draft,
            error: message(e),
            conflict: conflict ? first : undefined,
          };
      }
      const next = { ...edits() };
      for (const { key } of changes) {
        if (next[key] !== submitted[key]) continue;
        if (failure) next[key] = failure;
        else delete next[key];
      }
      setEdits(next);
    });
  }

  function Reset(props: { rows: Setting[]; label: string; bulk?: boolean }) {
    const rows = () =>
      props.rows.filter((s) => !props.bulk || !s.separate_reset);
    const note = () =>
      props.bulk && props.rows.find((s) => s.separate_reset)?.separate_reset;
    const id = `reset-${props.label.replaceAll(" ", "-")}`;
    function reset() {
      const next = { ...edits() };
      for (const s of rows()) delete next[s.key];
      setEdits(next);
      const changes = rows()
        .filter((s) => s.layer !== "default")
        .map(({ key }) => ({ key }));
      if (changes.length) save(changes);
    }
    return (
      <>
        <button
          type="button"
          class="btn"
          aria-describedby={note() ? id : undefined}
          disabled={
            rows().some((s) => edits()[s.key]?.pending) ||
            !rows().some((s) => s.layer !== "default" || edits()[s.key]?.error)
          }
          onClick={reset}
        >
          {props.label}
        </button>
        <Show when={note()}>
          <small id={id}>{note()}</small>
        </Show>
      </>
    );
  }

  function Field(s: Setting) {
    const edit = createMemo(() => edits()[s.key]);
    const value = createMemo(() => {
      const pending = edit()?.pending ?? edit()?.conflict;
      return pending ? (pending.value ?? s.default) : s.value;
    });
    const colors = s.accepted as Colors;
    const change = (value: unknown, draft?: Draft) =>
      save([{ key: s.key, value }], draft);
    const draft = () => edit()?.draft as string | undefined;
    const setDraft = (draft: Draft, error?: string) =>
      setEdits({
        ...edits(),
        [s.key]: {
          base: baseFor(s),
          draft,
          error,
        },
      });
    const description = `hint-${s.key}`;
    const range = s.accepted as { minimum: number; maximum: number };
    const list = () => (edit()?.draft ?? value()) as string[];
    const [adding, setAdding] = createSignal(false);
    const attributes = {
      "aria-label": s.label,
      "aria-describedby": description,
    };
    function retry() {
      const current = edit();
      if (!current?.conflict) return;
      discard(s.key);
      save([current.conflict], current.draft);
    }
    function commit(field: HTMLInputElement | HTMLTextAreaElement) {
      try {
        if (!field.validity.valid) throw Error(field.validationMessage);
        const parsed =
          s.control === "number"
            ? Number(field.value)
            : s.control === "json"
              ? JSON.parse(field.value)
              : field.value;
        if (parsed === null) throw Error("Enter a JSON object.");
        change(parsed, field.value);
      } catch (e) {
        setDraft(field.value, message(e));
      }
    }
    return (
      <fieldset
        class="setting"
        onFocusOut={() => {
          // Returning to the original input fires no change event on blur.
          const current = edit();
          if (current && !current.pending && !current.error) discard(s.key);
        }}
      >
        <legend>{s.label}</legend>
        <div class="flex">
          <strong aria-hidden="true">{s.label}</strong>
          <Show when={s.modified}>
            <span class="modified">Modified</span>
          </Show>
          <div class="spacer" />
          <Show when={s.control !== "color"}>
            <Reset rows={[s]} label="Reset" />
          </Show>
        </div>
        <div id={description}>
          {s.description}
          <Show when={s.control === "number" || typeof s.accepted === "string"}>
            {" "}
            ({hint(s)})
          </Show>
          <For each={s.rejected}>
            {(issue) => (
              <div class="warning">
                config.toml {issue.scope} · Rejected{" "}
                {JSON.stringify(issue.value)}. Accepted values: {hint(s)}
              </div>
            )}
          </For>
          <Show when={edit()?.error}>
            <div class="warning" role="alert">
              {edit()?.error}
              <Show when={edit()?.conflict}>
                {" "}
                Current value: {JSON.stringify(s.value)}
                <button type="button" onClick={() => discard(s.key)}>
                  Use current
                </button>
                <button type="button" onClick={retry}>
                  Use mine
                </button>
              </Show>
            </div>
          </Show>
        </div>
        <Switch>
          <Match when={s.control === "switch"}>
            <label>
              <input
                {...attributes}
                type="checkbox"
                checked={value() === true}
                onChange={(e) => change(e.currentTarget.checked)}
              />{" "}
              {value() ? "On" : "Off"}
            </label>
          </Match>
          <Match when={s.control === "choice"}>
            <select
              {...attributes}
              onChange={(e) => change(e.currentTarget.value)}
            >
              <For each={s.accepted as string[]}>
                {(option) => (
                  <option selected={value() === option}>{option}</option>
                )}
              </For>
            </select>
          </Match>
          <Match when={s.control === "number"}>
            <input
              {...attributes}
              type="number"
              min={range.minimum}
              max={range.maximum}
              required
              aria-invalid={!!edit()?.error}
              value={draft() ?? String(value())}
              onInput={(e) => setDraft(e.currentTarget.value)}
              onChange={(e) => commit(e.currentTarget)}
            />
          </Match>
          <Match when={s.control === "list"}>
            <div class="settingList">
              <Index each={adding() ? [...list(), ""] : list()}>
                {(item, i) => (
                  <div class="flex">
                    <input
                      type="text"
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
                disabled={adding()}
                onClick={(e) => {
                  setAdding(true);
                  e.currentTarget.parentElement
                    ?.querySelector<HTMLInputElement>("div:last-of-type input")
                    ?.focus();
                }}
              >
                Add item
              </button>
            </div>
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
          <Match when={s.control === "text" || s.control === "json"}>
            <textarea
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

  function Controls(props: { first: boolean }) {
    open = true;
    void refresh();
    onCleanup(() => {
      open = false;
      version++;
      setAll([]);
    });
    const [query, setQuery] = createSignal("");
    const [selected, setGroup] = createSignal("Appearance");
    const groups = createMemo(() =>
      [...new Set(all.map((s) => s.group))].sort(),
    );
    const group = () =>
      groups().includes(selected()) ? selected() : groups()[0];
    const words = createMemo(() =>
      query().toLowerCase().trim().split(/\s+/).filter(Boolean),
    );
    const results = createMemo(() => {
      const search = words();
      return all.filter((s) => {
        if (!search.length) return s.group === group();
        const text = [s.key, s.group, s.label, s.description, s.aliases]
          .join(" ")
          .toLowerCase();
        return search.every((word) => text.includes(word));
      });
    });
    return (
      <section class="settings">
        <div class="flex settingsBar">
          <input
            type="search"
            aria-label="Search settings"
            placeholder="Search settings"
            data-first={props.first ? "" : undefined}
            value={query()}
            onInput={(e) => setQuery(e.currentTarget.value)}
          />
          <select
            aria-label="Settings group"
            onChange={(e) => {
              setGroup(e.currentTarget.value);
              setQuery("");
            }}
          >
            <Show when={words().length}>
              <option selected disabled>
                All groups
              </option>
            </Show>
            <For each={groups()}>
              {(name) => (
                <option selected={!words().length && name === group()}>
                  {name}
                </option>
              )}
            </For>
          </select>
          <Reset bulk rows={all} label="Reset all settings" />
        </div>
        <Show when={error()}>
          <div class="warning" role="alert">
            {error()}{" "}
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
            <button type="button" class="link" onClick={refresh}>
              Retry
            </button>
          </div>
        </Show>
        <div role="status">
          <Show when={words().length}>
            {results().length} matching settings
          </Show>
        </div>
        <For each={[...new Set(results().map((s) => s.group))]}>
          {(name) => (
            <section aria-label={name}>
              <div class="flex">
                <h2>{name}</h2>
                <div class="spacer" />
                <Reset
                  bulk
                  rows={all.filter((s) => s.group === name)}
                  label={`Reset ${name.toLowerCase()}`}
                />
              </div>
              <Show when={name === "Appearance"}>
                <Preview />
              </Show>
              <For each={results().filter((s) => s.group === name)}>
                {Field}
              </For>
            </section>
          )}
        </For>
      </section>
    );
  }
  return { Controls, refresh, fail };
}
