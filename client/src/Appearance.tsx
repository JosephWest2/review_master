import { createSignal, For, Show } from "solid-js";
import { request } from "./api";

const fontKey = "viewer.code_font";
const themeKey = "viewer.color_scheme";
const ligaturesKey = "viewer.code_ligatures";
const fields = [fontKey, themeKey];
const keys = [...fields, ligaturesKey];
const label = (key: string) =>
  key === fontKey
    ? "Code font"
    : key === themeKey
      ? "Color scheme"
      : "Ligatures and arrows";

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
  let writes: Promise<void> | undefined;
  let font = "";
  let ligatures: boolean | undefined;

  // A file edit, another reader or Undo can supersede a pending font load.
  async function load() {
    // A notice can arrive between two writes. The last write reads back
    // all three preferences, including changes from another reader.
    if (writes) return;
    const id = ++version;
    try {
      const data = await request<{ settings: Setting[]; file_error?: string }>(
        "find_settings",
        { keys },
      );
      if (id !== version) return;
      setSettings(data.settings);
      // Reset builds its change list from these settings. Keep it disabled
      // until the latest read includes every completed write.
      setSaving(false);
      setError(data.file_error ?? "");
      const root = document.documentElement;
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
  function save(changes: { key: string; value?: string | boolean }[]) {
    // Keep the native control's latest selection while older reads finish.
    ++version;
    setSaving(true);
    const written = (writes ?? Promise.resolve()).then(async () => {
      let failure = "";
      try {
        await request("change_settings", { changes });
      } catch (e) {
        failure = e instanceof Error ? e.message : String(e);
      }
      if (written === writes) {
        writes = undefined;
        await load();
      }
      if (failure) setError(failure);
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
        <label class="ligatures">
          <input
            type="checkbox"
            checked={setting(ligaturesKey)?.value === true}
            disabled={!setting(ligaturesKey)}
            onChange={(e) =>
              save([{ key: ligaturesKey, value: e.currentTarget.checked }])
            }
          />
          {label(ligaturesKey)}
        </label>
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
