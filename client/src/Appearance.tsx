import { request } from "./api";
import { type Colors, cssColor } from "./ColorField";
import { readSizes } from "./Divider";
import { applyLook } from "./look";
import { Preview } from "./Preview";
import { previewed, type Setting, settingsWindow } from "./Settings";

export function appearance(notSaved: (text: string, key: string) => void) {
  const settings = settingsWindow(Preview, notSaved);
  let current = new Map<string, Setting>();
  let version = 0;
  let font = "";
  let ligatures: boolean | undefined;

  // A file edit, another reader or Undo can supersede a pending font load.
  async function load() {
    const id = ++version;
    const initial = id === 1 ? readSizes() : undefined;
    try {
      const { settings: rows } = await request<{ settings: Setting[] }>(
        "find_settings",
        { query: "appearance" },
      );
      initial?.(rows);
      if (id !== version) return;
      current = new Map(
        rows
          .filter((s) => previewed.includes(s.group) && s.control)
          .map((s) => [s.key, s]),
      );
      const setting = (key: string) => current.get(key)?.value;
      const theme = setting("viewer.color_scheme");
      const root = document.documentElement;
      const colors: Record<string, string | undefined> = {};
      for (const s of current.values())
        if (s.control === "color")
          colors[(s.accepted as Colors).property] = cssColor(s);
      const changed = applyLook({ theme: String(theme), colors });
      for (const side of ["added", "deleted"]) {
        const get = (suffix: string) => setting(`viewer.${side}_${suffix}`);
        const set = (suffix: string, value: string) =>
          root.style.setProperty(`--${side}${suffix}`, value);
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
        setting("viewer.diff_signs") === false ? "off" : "on";
      if (changed) document.dispatchEvent(new Event("rvw-theme"));
      const value = setting("viewer.code_font");
      const enabled = setting("viewer.code_ligatures") === true;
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
      if (id === version) settings.fail(e);
    }
  }

  return {
    load,
    Controls: settings.Controls,
    refresh: settings.refresh,
    find: settings.find,
    label: (key: string) => current.get(key)?.label ?? key,
    includes: (key: string) => !current.size || current.has(key),
  };
}
