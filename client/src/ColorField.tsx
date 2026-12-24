import { createEffect, createSignal, onCleanup, Show } from "solid-js";
import type { Setting } from "./Settings";

export interface Colors {
  color: string;
  property: string;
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

// What a colour comes to now. Many are mixed from others or see-through, and a
// picker holds only a solid colour, so paint it over the page, and that over
// what the browser has behind a see-through page. `el` is not
// displayed: a colour never eases there, so it cannot be read halfway. Its
// style is important, as a person's stylesheet can have rules for any element.
let pixel: CanvasRenderingContext2D | null | undefined;
function solidColor(el: HTMLElement, color: string) {
  pixel ??= document
    .createElement("canvas")
    .getContext("2d", { willReadFrequently: true });
  if (!pixel) return "#000000";
  el.style.setProperty("display", "none", "important");
  for (const css of ["Canvas", "var(--paper)", color]) {
    el.style.setProperty("color", css, "important");
    pixel.fillStyle = getComputedStyle(el).color;
    pixel.fillRect(0, 0, 1, 1);
  }
  const [r, g, b] = pixel.getImageData(0, 0, 1, 1).data;
  return `#${((r << 16) | (g << 8) | b).toString(16).padStart(6, "0")}`;
}

export function ColorField(props: {
  setting: Setting;
  description: string;
  invalid: boolean;
  value: string;
  line?: Setting;
  edit: (text: string) => void;
  save: (value: string, draft?: string) => void;
}) {
  const colors = props.setting.accepted as Colors;
  const [painted, repaint] = createSignal(0);
  const changed = () => repaint((n) => n + 1);
  document.addEventListener("rvw-theme", changed);
  onCleanup(() => document.removeEventListener("rvw-theme", changed));
  let probe!: HTMLElement;
  const [resolved, setResolved] = createSignal("#000000");
  createEffect(() => {
    painted();
    // A colour that is off shows the one its line has.
    const shown = props.value === colors.transparent ? props.line : undefined;
    const { property } = (shown ?? props.setting).accepted as Colors;
    // Only the daemon parses a colour, but it cannot always be asked again, and
    // the page then still has the colour from before.
    const own = String(props.setting.value);
    const color =
      (!shown && cssColor(props.setting)) ||
      (colors.choices.includes(own) ? `var(--${property})` : own);
    setResolved(
      props.setting.color_hex?.slice(0, 7) ?? solidColor(probe, color),
    );
  });
  return (
    <div class="colorField">
      <i ref={probe} hidden />
      <input
        aria-label={props.setting.label}
        aria-describedby={props.description}
        aria-invalid={props.invalid}
        value={props.value}
        onInput={(e) => props.edit(e.currentTarget.value)}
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
      <Show when={colors.transparent}>
        {(off) => (
          <button
            type="button"
            class="btn"
            aria-label={`${off()} for ${props.setting.label}`}
            aria-pressed={props.value === off()}
            onClick={() => props.save(off())}
          >
            {off()}
          </button>
        )}
      </Show>
    </div>
  );
}
