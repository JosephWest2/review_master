import { createSignal, For } from "solid-js";
import type { Command } from "./commands";
import { Overlay } from "./Overlay";
export function Palette(props: { commands: Command[]; close: () => void }) {
  const [search, setSearch] = createSignal("");
  const matches = () =>
    props.commands.filter(
      (c) =>
        c.enabled !== false &&
        c.name.toLowerCase().includes(search().toLowerCase()),
    );
  function run(command?: Command) {
    if (command) {
      props.close();
      command.run();
    }
  }
  return (
    <Overlay title="Commands and keys" close={props.close}>
      <input
        type="search"
        data-first
        aria-label="Find a command"
        onInput={(e) => setSearch(e.currentTarget.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.isComposing) {
            // Enter would also click the newly focused dialog's Close button.
            e.preventDefault();
            run(matches()[0]);
          }
        }}
      />
      <For each={matches()}>
        {(c) => (
          <button type="button" class="option" onClick={() => run(c)}>
            {c.name}
            <kbd>{[c.key].flat().join(" / ")}</kbd>
          </button>
        )}
      </For>
      <p class="hint">
        Use arrows, Page Up, Page Down, Home and End to read. Hold Shift to
        select lines. Click a name to select it, including in Peek. Hover for
        documentation. Click away or press Esc to clear. Esc or q closes what is
        open. Drag to select text or double-click a word. Ctrl or Cmd + C
        copies. Press g to follow, v to peek, w for uses or f to search this
        file. Ctrl-click (Cmd-click on macOS) follows directly. Alt+Left goes
        back. After a jump, arrows move by line or name. Press c to comment, or
        p to push code to a listening agent. Press t for Feedback. In a comment,
        Enter starts a line, Ctrl or Cmd + Enter posts and Escape keeps a draft.
      </p>
    </Overlay>
  );
}
