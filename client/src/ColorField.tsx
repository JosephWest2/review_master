import { Show } from "solid-js";

// Legacy palette names follow the scheme. Lowercase CSS names are literal.
export function cssColor(value: string) {
  return ["Green", "Red", "Blue", "Amber"].includes(value)
    ? `var(--${value.toLowerCase()})`
    : value;
}

// Native pickers take opaque sRGB hex even for a wide-gamut or translucent input.
function swatch(css: string) {
  const context = document.createElement("canvas").getContext("2d");
  if (!context) return "#000000";
  context.fillStyle = css;
  context.fillRect(0, 0, 1, 1);
  return (
    "#" +
    Array.from(context.getImageData(0, 0, 1, 1).data.slice(0, 3), (n) =>
      n.toString(16).padStart(2, "0"),
    ).join("")
  );
}

export function ColorField(props: {
  name: string;
  title: string;
  value: string;
  resolved: string;
  follow: string;
  allowOff: boolean;
  save: (value?: string) => void;
}) {
  return (
    <div class="colorField">
      <span>{props.title}</span>
      <div class="flex">
        <input
          aria-label={props.name}
          value={props.value}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
          }}
          onChange={(e) => {
            const value = e.currentTarget.value.trim();
            e.currentTarget.value = props.value;
            props.save(value);
          }}
        />
        <input
          type="color"
          aria-label={`Pick ${props.name}`}
          value={swatch(props.resolved)}
          onChange={(e) => props.save(e.currentTarget.value)}
        />
      </div>
      <div class="flex">
        <button type="button" class="link" onClick={() => props.save()}>
          {props.follow}
        </button>
        <Show when={props.allowOff}>
          <button
            type="button"
            class="link"
            aria-pressed={props.value === "Off"}
            onClick={() => props.save("Off")}
          >
            Off
          </button>
        </Show>
      </div>
    </div>
  );
}
