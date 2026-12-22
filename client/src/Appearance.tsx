import { createSignal, For, Show } from "solid-js";
import { request } from "./api";
import { readSizes, sizes } from "./Divider";

const fontKey = "viewer.code_font";
const themeKey = "viewer.color_scheme";
const ligaturesKey = "viewer.code_ligatures";
const addedKey = "viewer.added_color";
const deletedKey = "viewer.deleted_color";
const signsKey = "viewer.diff_signs";
const fields = [fontKey, themeKey, addedKey, deletedKey];
const toggles = [ligaturesKey, signsKey];
const keys = [...fields, ...toggles];
const labels: Record<string, string> = {
  [fontKey]: "Code font",
  [themeKey]: "Color scheme",
  [ligaturesKey]: "Ligatures and arrows",
  [addedKey]: "Added lines",
  [deletedKey]: "Deleted lines",
  [signsKey]: "Show + and − in comparisons",
};
const label = (key: string) => labels[key];

interface Setting {
  key: string;
  accepted: string[];
  value: string | boolean;
  layer: string;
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
      setSettings(data.settings.filter((s) => keys.includes(s.key)));
      setError(data.file_error ?? "");
      const root = document.documentElement;
      for (const [key, property] of [
        [addedKey, "--added"],
        [deletedKey, "--deleted"],
      ]) {
        const color = setting(key)?.value;
        if (typeof color === "string")
          root.style.setProperty(property, `var(--${color.toLowerCase()})`);
      }
      root.dataset.diffSigns =
        setting(signsKey)?.value === false ? "off" : "on";
      const theme = setting(themeKey)?.value;
      if (typeof theme === "string" && root.dataset.theme !== theme) {
        root.dataset.theme = theme;
        document.dispatchEvent(new Event("rvw-theme"));
      }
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
            {(key) => (
              <label>
                {label(key)}
                <select
                  data-first={props.first && key === fontKey ? "" : undefined}
                  disabled={!setting(key)}
                  onChange={(event) =>
                    save([{ key, value: event.currentTarget.value }])
                  }
                >
                  <For each={setting(key)?.accepted}>
                    {(option) => (
                      <option selected={setting(key)?.value === option}>
                        {option}
                      </option>
                    )}
                  </For>
                </select>
              </label>
            )}
          </For>
        </div>
        <For each={toggles}>
          {(key) => (
            <label class="appearanceToggle">
              <input
                type="checkbox"
                checked={setting(key)?.value === true}
                disabled={!setting(key)}
                onChange={(e) =>
                  save([{ key, value: e.currentTarget.checked }])
                }
              />
              {label(key)}
            </label>
          )}
        </For>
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
