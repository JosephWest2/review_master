import {
  type Accessor,
  createEffect,
  createUniqueId,
  For,
  type JSX,
  type Setter,
} from "solid-js";
import { choice } from "./commands";

// A field and the list it narrows down. The arrow keys move through the list while
// the focus stays in the field.
export function Choices<T>(props: {
  label: string;
  list: string;
  placeholder?: string;
  matches: T[];
  // What the list says when it is empty.
  none: string;
  index: Accessor<number>;
  setIndex: Setter<number>;
  // Named by what it is, not by position, so that another one taking the selected
  // position is announced.
  name: (match: T) => string;
  type: (text: string) => void;
  // Any key for the list, before it does something.
  key?: () => void;
  choose: (index: number) => void;
  // Enter, if it does something else than a click.
  enter?: (index: number) => void;
  title?: (match: T) => string;
  children: (match: T) => JSX.Element;
}) {
  // A closed window fades out beside one just opened, so ids differ in each.
  const listId = createUniqueId();
  // An id cannot hold a space.
  const optionId = (match: T) =>
    `${listId}-${encodeURIComponent(props.name(match))}`;
  const chosen = () => {
    const match = props.matches[props.index()];
    return match && optionId(match);
  };
  let list!: HTMLDivElement;
  createEffect(() => {
    props.matches;
    props.index();
    queueMicrotask(() =>
      list.querySelector(".chosen")?.scrollIntoView({ block: "nearest" }),
    );
  });
  return (
    <>
      <input
        data-first
        role="combobox"
        aria-label={props.label}
        aria-autocomplete="list"
        aria-controls={listId}
        aria-expanded={props.matches.length > 0}
        aria-activedescendant={chosen()}
        placeholder={props.placeholder}
        onInput={(e) => {
          props.type(e.currentTarget.value);
          props.setIndex(0);
        }}
        onKeyDown={(e) => {
          const id = choice(e, "open", "choose_previous", "choose_next");
          if (!id) return;
          // Enter would also click what has the focus next.
          e.preventDefault();
          if (id === "open")
            return (props.enter ?? props.choose)(props.index());
          props.key?.();
          const step = id === "choose_previous" ? -1 : 1;
          props.setIndex((i) =>
            Math.max(0, Math.min(i + step, props.matches.length - 1)),
          );
        }}
      />
      <div
        id={listId}
        role="listbox"
        // Otherwise a list that scrolls is a Tab stop of its own.
        tabindex="-1"
        class="finder"
        aria-label={props.list}
        ref={list}
        // Typing and the arrow keys go on in the field after a press here.
        onMouseDown={(e) => e.preventDefault()}
      >
        <For
          each={props.matches}
          fallback={<div class="hint">{props.none}</div>}
        >
          {(match, i) => (
            <button
              type="button"
              role="option"
              tabindex="-1"
              id={optionId(match)}
              aria-selected={props.index() === i()}
              class="option"
              aria-label={props.name(match)}
              title={props.title?.(match)}
              classList={{ chosen: props.index() === i() }}
              onClick={() => props.choose(i())}
            >
              {props.children(match)}
            </button>
          )}
        </For>
      </div>
    </>
  );
}
