import {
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
import { request } from "./api";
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
  rejected?: { scope: string; value: unknown };
}

type Change = { key: string; value?: unknown };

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
  const [pending, setPending] = createSignal<Record<string, Change>>({});
  const [drafts, setDrafts] = createStore<Record<string, string | undefined>>(
    {},
  );
  const [errors, setErrors] = createStore<Record<string, string>>({});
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

  // A native select can send several arrow-key changes while the first
  // is in flight. Keep the last choice visible even across close and reopen.
  let writes = Promise.resolve();
  function save(changes: Change[]) {
    const next = { ...pending() };
    for (const change of changes) {
      next[change.key] = change;
      setDrafts(change.key, undefined);
      setErrors(change.key, "");
    }
    setPending(next);
    writes = writes.then(async () => {
      try {
        await request("change_settings", { changes });
        await refresh();
      } catch (e) {
        if (changes.length === 1) {
          const [change] = changes;
          if (pending()[change.key] === change)
            setErrors(change.key, message(e));
        } else fail(e);
      }
      const remaining = { ...pending() };
      for (const change of changes) {
        if (remaining[change.key] === change) delete remaining[change.key];
      }
      setPending(remaining);
    });
  }
  function Reset(props: { rows: Setting[]; label: string }) {
    const saved = () => props.rows.filter((s) => s.layer !== "default");
    function reset() {
      for (const s of props.rows) {
        setDrafts(s.key, undefined);
        setErrors(s.key, "");
      }
      if (saved().length) save(saved().map(({ key }) => ({ key })));
    }
    return (
      <button
        type="button"
        class="btn"
        disabled={
          props.rows.some((s) => pending()[s.key]) ||
          !props.rows.some((s) => s.layer !== "default" || errors[s.key])
        }
        onClick={reset}
      >
        {props.label}
      </button>
    );
  }

  const byKey = createMemo(() => new Map(all.map((s) => [s.key, s])));
  function displayed(s?: Setting) {
    if (!s) return undefined;
    return pending()[s.key] ? (pending()[s.key]?.value ?? s.default) : s.value;
  }

  function Field(s: Setting) {
    const value = createMemo(() => displayed(s));
    const colors = s.accepted as Colors;
    const change = (value: unknown) => save([{ key: s.key, value }]);
    const draft = () => drafts[s.key];
    const setDraft = (text: string) => setDrafts(s.key, text);
    const description = `hint-${s.key}`;
    const range = s.accepted as { minimum: number; maximum: number };
    const list = () => value() as string[];
    const [adding, setAdding] = createSignal(false);
    const attributes = {
      "aria-label": s.label,
      "aria-describedby": description,
    };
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
        change(parsed);
      } catch (e) {
        setErrors(s.key, message(e));
      }
    }
    return (
      <fieldset class="setting">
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
          <Show when={s.rejected}>
            {(issue) => (
              <div class="warning">
                config.toml {issue().scope} · Rejected{" "}
                {JSON.stringify(issue().value)}. Accepted values: {hint(s)}
              </div>
            )}
          </Show>
          <Show when={errors[s.key]}>
            <div class="warning" role="alert">
              {errors[s.key]}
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
              aria-invalid={!!errors[s.key]}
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
                      onChange={(e) => {
                        const items = [...list()];
                        items[i] = e.currentTarget.value;
                        change(items);
                        setAdding(false);
                      }}
                    />
                    <button
                      type="button"
                      onClick={() => {
                        if (i < list().length)
                          change(list().filter((_, j) => j !== i));
                        else setAdding(false);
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
              invalid={!!errors[s.key]}
              value={draft() ?? String(value())}
              edit={setDraft}
              line={colors.follows ? byKey().get(colors.follows) : undefined}
              save={change}
            />
          </Match>
          <Match when={s.control === "text" || s.control === "json"}>
            <textarea
              aria-invalid={!!errors[s.key]}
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
          <Reset rows={all} label="Reset all settings" />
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
