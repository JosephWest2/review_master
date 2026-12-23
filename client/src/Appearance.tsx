import { createMemo, createSignal, For, Show } from "solid-js";
import { request } from "./api";
import { ColorField, cssColor } from "./ColorField";
import { readSizes, sizes } from "./Divider";

const fontKey = "viewer.code_font";
const themeKey = "viewer.color_scheme";
const ligaturesKey = "viewer.code_ligatures";
const addedKey = "viewer.added_color";
const deletedKey = "viewer.deleted_color";
const signsKey = "viewer.diff_signs";
const fields = [fontKey, themeKey, addedKey, deletedKey];
const toggles = [ligaturesKey, signsKey];
const sides = ["added", "deleted"];
const details = {
  line_tint: "Line tint",
  highlight: "Word highlight",
  highlight_color: "Highlight color",
  underline: "Underline",
};
const keys = [...fields, ...toggles];
const labels: Record<string, string> = {
  [fontKey]: "Code font",
  [themeKey]: "Color scheme",
  [ligaturesKey]: "Ligatures and arrows",
  [addedKey]: "Added lines",
  [deletedKey]: "Deleted lines",
  [signsKey]: "Show + and − in comparisons",
};
for (const side of sides) {
  keys.push(`viewer.${side}_keep_syntax`);
  labels[`viewer.${side}_keep_syntax`] = `${side} keep syntax colors`;
  for (const [suffix, title] of Object.entries(details)) {
    const key = `viewer.${side}_${suffix}`;
    keys.push(key);
    labels[key] = `${side} ${title.toLowerCase()}`;
  }
}
const label = (key: string) => labels[key];

interface Setting {
  key: string;
  accepted: string[] | { choices: string[] };
  value: string | boolean;
  layer: string;
  color_hex?: string;
}

export function appearance() {
  const [settings, setSettings] = createSignal<Setting[]>([]);
  const [error, setError] = createSignal("");
  const [saving, setSaving] = createSignal(false);
  const setting = (key: string) => settings().find((s) => s.key === key);
  let version = 0;
  let font = "";
  let ligatures: boolean | undefined;

  // A file edit, another reader or Undo can supersede a pending font load.
  async function load() {
    const id = ++version;
    const initial = id === 1 ? readSizes() : undefined;
    try {
      const data = await request<{ settings: Setting[]; file_error?: string }>(
        "find_settings",
        { keys: initial ? [...keys, ...sizes.map((p) => p.key)] : keys },
      );
      initial?.(data.settings);
      if (id !== version) return;
      const theme = data.settings.find((s) => s.key === themeKey)?.value;
      const root = document.documentElement;
      const changed = typeof theme === "string" && root.dataset.theme !== theme;
      if (changed) root.dataset.theme = theme;
      setSettings(data.settings.filter((s) => keys.includes(s.key)));
      setError(data.file_error ?? "");
      for (const side of sides) {
        const get = (suffix: string) =>
          setting(`viewer.${side}_${suffix}`)?.value;
        const set = (suffix: string, value: string) =>
          root.style.setProperty(`--${side}${suffix}`, value);
        function color(property: string, suffix: string) {
          const field = setting(`viewer.${side}_${suffix}`);
          const value = field?.color_hex ?? field?.value;
          if (typeof value !== "string") return;
          if (value === "Line")
            root.style.removeProperty(`--${side}${property}`);
          else if (value === "Off") set(property, "transparent");
          else set(property, cssColor(value));
        }
        color("", "color");
        color("-highlight", "highlight_color");
        color("-underline", "underline");
        const tint = get("line_tint");
        set("-tint", tint === "Off" ? "0%" : tint === "Faint" ? "5%" : "10%");
        set("-strength", get("highlight") === "Faint" ? "14%" : "20%");
        root.toggleAttribute(`data-${side}-off`, get("highlight") === "Off");
        root.toggleAttribute(
          `data-${side}-syntax`,
          get("keep_syntax") === true,
        );
      }
      root.dataset.diffSigns =
        setting(signsKey)?.value === false ? "off" : "on";
      if (changed) document.dispatchEvent(new Event("rvw-theme"));
      const value = setting(fontKey)?.value;
      const enabled = setting(ligaturesKey)?.value === true;
      if (
        typeof value !== "string" ||
        (value === font && enabled === ligatures)
      )
        return;
      const system = value === "System monospace";
      const family = system ? "ui-monospace" : JSON.stringify(value);
      if (!system && value !== font)
        await document.fonts.load(`13px ${family}`);
      if (id !== version) return;
      font = value;
      ligatures = enabled;
      root.dataset.font = font;
      root.dataset.ligatures = enabled ? "on" : "off";
      root.style.setProperty("--code-font", family);
      document.dispatchEvent(new Event("rvw-font"));
    } catch (e) {
      if (id === version) setError(e instanceof Error ? e.message : String(e));
    }
  }

  // Keep native selects focusable while arrow keys generate successive edits.
  let writes = Promise.resolve();
  function save(changes: { key: string; value?: string | boolean }[]) {
    setSaving(true);
    const written = writes.then(async () => {
      try {
        await request("change_settings", { changes });
        if (written === writes) await load();
      } catch (e) {
        await load();
        setError(e instanceof Error ? e.message : String(e));
      } finally {
        if (written === writes) setSaving(false);
      }
    });
    writes = written;
  }

  const modified = () => settings().filter((s) => s.layer !== "default");
  function Toggle(props: { name: string; title?: string }) {
    const key = props.name;
    return (
      <label class="appearanceToggle">
        <input
          aria-label={label(key)}
          type="checkbox"
          checked={setting(key)?.value === true}
          disabled={!setting(key)}
          onChange={(e) => save([{ key, value: e.currentTarget.checked }])}
        />
        {props.title ?? label(key)}
      </label>
    );
  }
  function Field(props: { name: string; first?: boolean; title?: string }) {
    const key = props.name;
    const accepted = () => setting(key)?.accepted;
    const choices = () => {
      const list = accepted();
      return Array.isArray(list) ? list : list?.choices;
    };
    const value = createMemo(() => String(setting(key)?.value ?? ""));
    const line = key.startsWith("viewer.added_") ? addedKey : deletedKey;
    function resolved() {
      // Read the settings snapshot even when only the scheme changed.
      const field = setting(["Line", "Off"].includes(value()) ? line : key);
      const color = field?.color_hex ?? cssColor(String(field?.value));
      return color.startsWith("var(")
        ? getComputedStyle(document.documentElement).getPropertyValue(
            color.slice(4, -1),
          )
        : color;
    }
    return (
      <Show
        when={accepted() && !Array.isArray(accepted())}
        fallback={
          <label>
            {props.title ?? label(key)}
            <select
              aria-label={label(key)}
              data-first={props.first && key === fontKey ? "" : undefined}
              disabled={!setting(key)}
              onChange={(e) => save([{ key, value: e.currentTarget.value }])}
            >
              <For each={choices()}>
                {(option) => (
                  <option selected={value() === option}>{option}</option>
                )}
              </For>
            </select>
          </label>
        }
      >
        <ColorField
          name={label(key)}
          title={props.title ?? label(key)}
          value={value()}
          resolved={resolved()}
          follow={key === line ? "Follow scheme" : "Follow line"}
          allowOff={!!choices()?.includes("Off")}
          save={(value) => save([{ key, value }])}
        />
      </Show>
    );
  }
  function Controls(props: { first: boolean }) {
    return (
      <section class="appearance" aria-label="Appearance">
        <div class="flex">
          <h2>Appearance</h2>
          <div class="spacer" />
          <button
            type="button"
            class="btn"
            disabled={saving() || !modified().length}
            onClick={() => save(modified().map(({ key }) => ({ key })))}
          >
            Reset appearance
          </button>
        </div>
        <Show when={error()}>
          <div class="warning" role="alert">
            {error()}
            <button type="button" class="link" onClick={load}>
              Retry
            </button>
          </div>
        </Show>
        <div class="appearanceFields">
          <For each={fields}>
            {(key) => <Field name={key} first={props.first} />}
          </For>
        </div>
        <For each={toggles}>{(key) => <Toggle name={key} />}</For>
        <pre class="appearancePreview">
          <code>
            <span class="t-comment">{"// Check the status"}</span>
            {"\n"}
            <span class="t-keyword">const</span>{" "}
            <span class="t-function">ready</span>
            {" = (status) "}
            <span class="t-operator">{"=>"}</span>
            {" {\n  "}
            <span class="t-keyword">return</span>
            {" status "}
            <span class="t-operator">===</span>{" "}
            <span class="t-string">"ready"</span>
            {";\n};"}
          </code>
        </pre>
        <div class="appearanceFields">
          <For each={sides}>
            {(side) => {
              const prefix = `viewer.${side}_`;
              const syntax = `${prefix}keep_syntax`;
              const added = side === "added";
              return (
                <fieldset class="diffSettings">
                  <legend>{added ? "Added" : "Deleted"}</legend>
                  <pre class="appearancePreview">
                    <code class={added ? "head" : "base"}>
                      <span class="t-keyword">return</span>{" "}
                      <span class="word t-string">
                        {added ? '"ready"' : '"busy"'}
                      </span>
                      ;
                    </code>
                  </pre>
                  <For each={Object.entries(details)}>
                    {([suffix, title]) => (
                      <Field name={prefix + suffix} title={title} />
                    )}
                  </For>
                  <Toggle name={syntax} title="Keep syntax colors" />
                </fieldset>
              );
            }}
          </For>
        </div>
      </section>
    );
  }
  return {
    load,
    Controls,
    label,
    includes: (key: string) => keys.includes(key),
  };
}
