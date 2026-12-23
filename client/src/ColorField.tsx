import { createMemo, createSignal, onCleanup, Show } from "solid-js";
import type { Setting } from "./Settings";

export interface Colors {
  color: string;
  choices: string[];
  palette: string[];
  follows: string | null;
  transparent: string | null;
}

// Only paint the daemon's parsed colour or a declared palette entry.
// The person's spelling belongs in the text field alone.
export function cssColor(s?: Setting) {
  if (!s) return;
  if (s.color_hex) return s.color_hex;
  const colors = s.accepted as Colors;
  if (s.value === colors.transparent) return "transparent";
  const name = colors.palette.find((item) => item === s.value);
  if (name) return `var(--${name.toLowerCase()})`;
}

export function ColorField(props: {
  setting: Setting;
  description: string;
  invalid: boolean;
  value: string;
  line?: Setting;
  edit: (text: string) => void;
  save: (value?: string, draft?: string) => void;
}) {
  const colors = props.setting.accepted as Colors;
  const follow = colors.follows ? "Follow line" : "Follow scheme";
  const [scheme, setScheme] = createSignal(
    document.documentElement.dataset.theme,
  );
  const changed = () => setScheme(document.documentElement.dataset.theme);
  document.addEventListener("rvw-theme", changed);
  onCleanup(() => document.removeEventListener("rvw-theme", changed));
  const resolved = createMemo(() => {
    let color = cssColor(props.setting);
    if (!color || color === "transparent") color = cssColor(props.line);
    if (!color) return "#000000";
    if (color.startsWith("var(")) {
      scheme();
      color = getComputedStyle(document.documentElement)
        .getPropertyValue(color.slice(4, -1))
        .trim();
    }
    return color.slice(0, 7);
  });
  return (
    <div class="colorField">
      <div class="flex">
        <input
          aria-label={props.setting.label}
          aria-describedby={props.description}
          aria-invalid={props.invalid}
          value={props.value}
          onInput={(e) => props.edit(e.currentTarget.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.isComposing) e.currentTarget.blur();
          }}
          onChange={(e) =>
            props.save(e.currentTarget.value.trim(), e.currentTarget.value)
          }
        />
        <input
          type="color"
          aria-label={`Pick ${props.setting.label}`}
          aria-describedby={props.description}
          value={resolved()}
          onChange={(e) => {
            const value = e.currentTarget.value;
            e.currentTarget.value = resolved();
            props.save(value, value);
          }}
        />
      </div>
      <div class="flex">
        <button
          type="button"
          class="link"
          aria-label={`${follow} for ${props.setting.label}`}
          onClick={() => props.save()}
        >
          {follow}
        </button>
        <Show when={colors.transparent}>
          {(off) => (
            <button
              type="button"
              class="link"
              aria-pressed={props.value === off()}
              onClick={() => props.save(off())}
            >
              {off()}
            </button>
          )}
        </Show>
      </div>
    </div>
  );
}
