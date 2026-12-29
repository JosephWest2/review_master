import { createEffect, For, on, onCleanup, onMount } from "solid-js";
import type { Locations } from "./locations";
import { resultRow } from "./look";
import { candidateContent } from "./viewer/candidate";
import "./definition-results.css";

export function DefinitionResults(props: { locations: Locations }) {
  const { locations } = props;
  let scroller!: HTMLDivElement;
  // Scroll only this list. A declaration and its path share one stop, and
  // their combined height depends on the current font and zoom.
  function reveal() {
    const row = scroller.children[locations.index()];
    if (!row) return;
    const box = scroller.getBoundingClientRect();
    const hit = row.getBoundingClientRect();
    if (hit.top < box.top || hit.height > box.height)
      scroller.scrollTop += Math.floor(hit.top - box.top);
    else if (hit.bottom > box.bottom)
      scroller.scrollTop += Math.ceil(hit.bottom - box.bottom);
  }
  createEffect(
    on([locations.list, locations.index], () => {
      if (locations.index() < 0) scroller.scrollTop = 0;
      else reveal();
    }),
  );
  onMount(() => {
    const observer = new ResizeObserver(reveal);
    observer.observe(scroller);
    onCleanup(() => observer.disconnect());
  });
  return (
    <div
      ref={scroller}
      class="results candidateRows"
      style={{ "--row-height": `${resultRow()}px` }}
    >
      <For each={locations.list()?.locations}>
        {(hit, index) => {
          const { path, lines, base_lines } = hit.target;
          const line = (lines ?? base_lines)?.[0]?.[0] ?? 0;
          const form = hit.preview ?? "";
          const label = [form, `${path}:${line}`, hit.reason]
            .filter(Boolean)
            .join(" · ");
          return (
            <button
              type="button"
              class="candidateRow"
              data-index={index()}
              classList={{ chosen: locations.index() === index() }}
              title={label}
              aria-label={label}
              aria-current={locations.index() === index() ? "true" : undefined}
              onClick={() => locations.select(index())}
            >
              {candidateContent(path, line, form)}
            </button>
          );
        }}
      </For>
    </div>
  );
}
