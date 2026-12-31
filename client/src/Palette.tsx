import {
  createEffect,
  createMemo,
  createSignal,
  on,
  Show,
  untrack,
} from "solid-js";
import { Choices } from "./Choices";
import { type Command, finds, nameOf } from "./commands";
import { Keys, Overlay, type SymbolBox } from "./Overlay";
export function Palette(props: {
  commands: Command[];
  change: () => void;
  close: () => void;
  symbols: (id: SymbolBox) => void;
}) {
  const [search, setSearch] = createSignal("");
  const [index, setIndex] = createSignal(0);
  // First those named as typed, then those with each word in their name.
  const matches = createMemo(() => {
    const text = search().toLowerCase();
    const rank = (c: Command) =>
      nameOf(c).toLowerCase().includes(text)
        ? 0
        : [nameOf(c), c].findIndex((where) => finds(where, text)) + 1 || 3;
    const usable = props.commands.filter((c) => c.enabled !== false);
    return [0, 1, 2].flatMap((n) => usable.filter((c) => rank(c) === n));
  });
  // The mark stays on its command when others come or go, because the person has
  // seen it there. Without that command it is on the first.
  createEffect(
    on(matches, (now, before) => {
      const i = untrack(index);
      const marked = before?.[i];
      if (!marked) return;
      const same = (c?: Command) => !!c && nameOf(c) === nameOf(marked);
      if (!same(now[i])) setIndex(Math.max(0, now.findIndex(same)));
    }),
  );
  return (
    <Overlay
      class="lookup"
      title="Commands and keys"
      close={props.close}
      symbols={props.symbols}
    >
      <Choices
        label="Find a command"
        list="Matching commands"
        matches={matches()}
        none="No matching commands"
        index={index}
        setIndex={setIndex}
        name={nameOf}
        type={setSearch}
        choose={(i) => {
          const command = matches()[i];
          if (!command) return;
          props.close();
          command.run();
        }}
      >
        {(c) => (
          <>
            {nameOf(c)}
            <Show when={c.id}>
              {(id) => (
                <small>
                  <Keys id={id()} />
                </small>
              )}
            </Show>
          </>
        )}
      </Choices>
      <p class="hint">
        Click a name to select it. Hover for documentation. Click away to clear.
        Drag to select text or double-click a word. Ctrl-click (Cmd-click on
        macOS) follows a name.{" "}
        <button type="button" class="link" onClick={props.change}>
          Change shortcuts
        </button>
      </p>
    </Overlay>
  );
}
