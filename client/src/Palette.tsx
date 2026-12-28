import { createSignal, For, Show } from "solid-js";
import { type Command, is, nameOf } from "./commands";
import { Keys, Overlay } from "./Overlay";
export function Palette(props: {
  commands: Command[];
  change: () => void;
  close: () => void;
}) {
  const [search, setSearch] = createSignal("");
  const matches = () =>
    props.commands.filter(
      (c) =>
        c.enabled !== false &&
        nameOf(c).toLowerCase().includes(search().toLowerCase()),
    );
  function run(command?: Command) {
    if (command) {
      props.close();
      command.run();
    }
  }
  return (
    <Overlay class="lookup" title="Commands and keys" close={props.close}>
      <input
        type="search"
        data-first
        aria-label="Find a command"
        onInput={(e) => setSearch(e.currentTarget.value)}
        onKeyDown={(e) => {
          if (is(e, "open")) {
            // Enter would also click the newly focused dialog's Close button.
            e.preventDefault();
            run(matches()[0]);
          }
        }}
      />
      <For
        each={matches()}
        fallback={<p role="status">No matching commands</p>}
      >
        {(c) => (
          <button type="button" class="option" onClick={() => run(c)}>
            {nameOf(c)}
            <Show when={c.id}>
              {(id) => (
                <small>
                  <Keys id={id()} />
                </small>
              )}
            </Show>
          </button>
        )}
      </For>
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
