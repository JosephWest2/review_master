import { createMemo, createSignal, Show } from "solid-js";
import { Choices } from "./Choices";
import { type Command, finds, nameOf } from "./commands";
import { Keys, Overlay } from "./Overlay";
export function Palette(props: {
  commands: Command[];
  change: () => void;
  close: () => void;
}) {
  const [search, setSearch] = createSignal("");
  const [index, setIndex] = createSignal(0);
  // Those with the words in their name come first.
  const matches = createMemo(() => {
    const usable = props.commands.filter((c) => c.enabled !== false);
    const named = usable.filter((c) => finds(nameOf(c), search()));
    const others = usable.filter((c) => !named.includes(c));
    return [...named, ...others.filter((c) => finds(c, search()))];
  });
  return (
    <Overlay class="lookup" title="Commands and keys" close={props.close}>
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
        Click a name to select it, including in Peek. Hover for documentation.
        Click away to clear. Drag to select text or double-click a word.
        Ctrl-click (Cmd-click on macOS) follows a name.{" "}
        <button type="button" class="link" onClick={props.change}>
          Change shortcuts
        </button>
      </p>
    </Overlay>
  );
}
