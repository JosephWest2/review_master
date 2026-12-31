import { createSignal, type JSX, onCleanup, onMount, Show } from "solid-js";
import { choice, closes, type Shortcut } from "./commands";
import { Icon } from "./Icon";
import { Keys } from "./Overlay";
import "./menu.css";

// A button and the choices under it. They stay while the reader chooses. The browser
// lays them over the page, closes them at a click elsewhere, and gives the focus back.
export function Menu(props: {
  id: string;
  // What the button says to those who do not see it, and in its tip.
  label: string;
  class?: string;
  busy?: boolean;
  button: JSX.Element;
  children: JSX.Element;
  closed?: () => void;
}) {
  const [open, setOpen] = createSignal(false);
  let button!: HTMLButtonElement;
  let menu!: HTMLDivElement;
  // What stands beside an item in its row is reached from there, by Right.
  const beside = "[data-beside]";
  const items = () => [
    ...menu.querySelectorAll<HTMLElement>(`[role^=menuitem]:not(${beside})`),
  ];
  function place() {
    if (!open()) return;
    const { right, bottom } = button.getBoundingClientRect();
    menu.style.setProperty("--menu-right", `${right}px`);
    menu.style.setProperty("--menu-top", `${bottom + 4}px`);
  }
  onMount(() => {
    window.addEventListener("resize", place);
    onCleanup(() => window.removeEventListener("resize", place));
  });
  function key(e: KeyboardEvent) {
    // The focus goes on from the button.
    if (e.key === "Tab") return menu.hidePopover();
    const all = items();
    const here = document.activeElement as HTMLElement;
    const own = here.matches(beside) ? here.previousElementSibling : here;
    const at = all.indexOf(own as HTMLElement);
    const step = choice(e, "choose_previous", "choose_next");
    if (closes(e)) menu.hidePopover();
    else if (step === "choose_next") all[(at + 1) % all.length]?.focus();
    else if (step) all.at(Math.max(at, 0) - 1)?.focus();
    else if (e.key === "ArrowLeft") all[at]?.focus();
    else if (e.key === "ArrowRight")
      own?.parentElement?.querySelector<HTMLElement>(beside)?.focus();
    else if (e.key === "Home") all[0]?.focus();
    else if (e.key === "End") all.at(-1)?.focus();
    else return;
    e.preventDefault();
  }
  return (
    <>
      <button
        type="button"
        class={props.class}
        ref={button}
        popovertarget={props.id}
        aria-haspopup="menu"
        aria-expanded={open()}
        aria-busy={props.busy}
        aria-label={props.label}
        title={open() ? undefined : props.label}
      >
        {props.button}
      </button>
      <div
        class="menu"
        data-area="pop-up"
        id={props.id}
        ref={menu}
        popover="auto"
        role="menu"
        // It keeps the focus, and with it the keys, after a click between the choices.
        tabindex="-1"
        aria-label={props.label}
        onBeforeToggle={(e) => {
          setOpen(e.newState === "open");
          if (!open()) return props.closed?.();
          place();
          const all = items();
          const first = all.find((item) => item.ariaChecked === "true");
          for (const item of all) item.autofocus = item === (first ?? all[0]);
        }}
        onFocusOut={({ relatedTarget: next }) => {
          if (next instanceof Node && next !== button && !menu.contains(next))
            menu.hidePopover();
        }}
        onKeyDown={key}
      >
        {props.children}
      </div>
    </>
  );
}

export function MenuChoice(props: {
  // One of its group, or by itself on or off.
  one?: boolean;
  chosen: boolean;
  icon: Parameters<typeof Icon>[0]["name"];
  keys?: Shortcut;
  choose: () => void;
  children: JSX.Element;
}) {
  return (
    // biome-ignore lint/a11y/useAriaPropsSupportedByRole: Both roles have it.
    <button
      type="button"
      role={props.one ? "menuitemradio" : "menuitemcheckbox"}
      aria-checked={props.chosen}
      tabindex="-1"
      onClick={() => props.choose()}
    >
      <Icon name="check" />
      <Icon name={props.icon} />
      <span>{props.children}</span>
      <Show when={props.keys}>{(id) => <Keys id={id()} />}</Show>
    </button>
  );
}
