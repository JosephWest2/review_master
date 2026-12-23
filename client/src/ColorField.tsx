import { Show } from "solid-js";

// Legacy palette names follow the scheme. Lowercase CSS names are literal.
export function cssColor(value: string) {
  return ["Green", "Red", "Blue", "Amber"].includes(value)
    ? `var(--${value.toLowerCase()})`
    : value;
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
          value={props.resolved.trim().slice(0, 7)}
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
