import { request } from "./api";
import { type Colors, cssColor } from "./ColorField";
import { readSizes } from "./Divider";
import { applyLook, applyStylesheet, applyText, type Scheme } from "./look";
import { applyMotion, holdMotion } from "./motion";
import { Preview } from "./Preview";
import {
  type FileState,
  LIGHT,
  NO_SCHEME,
  previewed,
  type Setting,
  settingsWindow,
} from "./Settings";

const systemFonts = new Map([
  ["System", "system-ui"],
  ["System monospace", "ui-monospace"],
]);
const parts = "viewer.show.";
const GLOW = "viewer.glow";

export function appearance(
  notSaved: (text: string, keys: string[]) => void,
  takeDown: (settled: (keys: string[]) => boolean) => void,
  repo: () => string,
  wrap: (on: boolean) => void,
) {
  const settings = settingsWindow(Preview, notSaved, takeDown);
  let current = new Map<string, Setting>();
  let version = 0;
  let loaded = "";

  // A repository can have its own. Without one, or if it is gone, the
  // window's value counts.
  async function own(setting: string, repo: string) {
    if (!repo) return;
    try {
      const { settings } = await request<{ settings: Setting[] }>(
        "get_setting",
        { setting, repo },
      );
      return settings[0];
    } catch {
      return;
    }
  }

  // A file edit, another reader or Undo can supersede a pending font load.
  async function load() {
    const id = ++version;
    const initial = id === 1 ? readSizes() : undefined;
    try {
      const [{ settings: rows, ...file }, tab, glow] = await Promise.all([
        request<{ settings: Setting[] } & FileState>("find_settings", {
          query: "appearance",
        }),
        own("viewer.tab_width", repo()),
        own(GLOW, repo()),
      ]);
      initial?.(rows);
      if (id !== version) return;
      settings.heard(file);
      current = new Map(
        rows
          .filter((s) => previewed.includes(s.group) && s.control)
          .map((s) => [s.key, s]),
      );
      const setting = (key: string) => current.get(key)?.value;
      const scheme = (key: string, light: boolean): Scheme => ({
        theme: String(setting(key)),
        colors: {
          ...Object.fromEntries(
            [...current.values()]
              .filter((s) => s.control === "color")
              .filter((s) => (s.group === LIGHT) === light)
              .map((s) => [(s.accepted as Colors).property, cssColor(s)]),
          ),
          // One for both schemes.
          glow: cssColor(glow ?? current.get(GLOW)),
        },
      });
      holdMotion();
      const restyled = applyStylesheet(
        setting("viewer.stylesheet_enabled") === true
          ? String(setting("viewer.stylesheet"))
          : "",
      );
      const change = (side: string) => ({
        tint: setting(`viewer.${side}_line_tint`),
        highlight: setting(`viewer.${side}_highlight`),
        syntax: setting(`viewer.${side}_keep_syntax`),
      });
      const changed = applyLook(
        {
          ...scheme("viewer.color_scheme", false),
          light:
            setting("viewer.light_scheme") === NO_SCHEME
              ? undefined
              : scheme("viewer.light_scheme", true),
          added: change("added"),
          deleted: change("deleted"),
        },
        restyled,
      );
      if (changed) document.dispatchEvent(new Event("rvw-theme"));
      applyMotion(setting("viewer.motion"));
      const wrapped = setting("viewer.wrap_lines");
      if (typeof wrapped === "boolean") wrap(wrapped);
      const font = (key: string) => {
        const name = String(setting(key));
        return systemFonts.get(name) ?? JSON.stringify(name);
      };
      const share = (key: string) => String(Number(setting(key)) / 100);
      const columns = Number(setting("viewer.document_width"));
      const text = {
        css: {
          "interface-scale": share("viewer.interface_scale"),
          "code-scale": share("viewer.code_scale"),
          "line-spacing": share("viewer.line_spacing"),
          "list-spacing": share("viewer.list_spacing"),
          "prose-scale": share("viewer.prose_scale"),
          "note-height": `${setting("viewer.note_height")}vh`,
          // 0 is the whole width of the pane. Less than 40 reads as 40.
          "document-width": columns ? `${Math.max(40, columns)}ch` : "100cqw",
          "card-lines": String(setting("viewer.card_lines")),
          "tab-width": String(tab?.value ?? setting("viewer.tab_width")),
          "interface-font": font("viewer.interface_font"),
          "code-font": font("viewer.code_font"),
        },
        data: {
          font: String(setting("viewer.code_font")),
          ligatures: setting("viewer.code_ligatures") === true ? "on" : "off",
          hide: [...current.values()]
            .filter((s) => s.key.startsWith(parts) && s.value === false)
            .map((s) => s.key.slice(parts.length))
            .join(" "),
        },
      };
      // Nothing is measured in a bundled font before it has arrived.
      const fonts = `${text.css["code-font"]}, ${text.css["interface-font"]}`;
      const arrived = fonts !== loaded;
      if (arrived) await document.fonts.load(`13px ${fonts}`);
      if (id !== version) return;
      loaded = fonts;
      applyText(text, arrived || restyled);
    } catch (e) {
      if (id === version) settings.fail(e);
    }
  }

  return {
    load,
    Controls: settings.Controls,
    refresh: settings.refresh,
    fileWarning: settings.fileWarning,
    find: settings.find,
    choose: settings.choose,
    saved: settings.saved,
    includes: (key: string) => !current.size || current.has(key),
  };
}
