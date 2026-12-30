import { For, Show } from "solid-js";
import { Icon } from "./Icon";
import { Menu, MenuChoice } from "./Menu";

// How a comparison is laid out, how much of the file it shows, and whether long
// lines wrap. The button shows the layout, and says so when it leaves out lines.
export function ViewMenu(props: {
  // Also a choice whose rows are on their way.
  now: {
    newOnly: boolean;
    baseVisit: boolean;
    split: boolean;
    changes: boolean;
  };
  wrap: boolean;
  busy: boolean;
  split: (on: boolean) => void;
  newOnly: () => void;
  changes: (on: boolean) => void;
  toggleWrap: () => void;
}) {
  const layouts = [
    { name: "Unified", icon: "unified", run: () => props.split(false) },
    {
      name: "Split",
      icon: "split",
      keys: "split",
      run: () => props.split(true),
    },
    { name: "New only", icon: "new", keys: "new_side", run: props.newOnly },
  ] as const;
  const layout = () => {
    const { newOnly, baseVisit, split } = props.now;
    return layouts[newOnly && !baseVisit ? 2 : newOnly || split ? 1 : 0];
  };
  const amount = () => (props.now.changes ? "Changes only" : "Whole file");
  return (
    <Menu
      id="view-menu"
      class="viewButton"
      label={`View: ${[layout().name, amount(), ...(props.wrap ? ["Wrap lines"] : [])].join(", ")}`}
      busy={props.busy}
      button={
        <>
          <Icon name={layout().icon} />
          <Show when={layout().icon === "new"}>
            <span class="partial">New only</span>
          </Show>
          <Show when={props.now.changes}>
            <Icon name="changes" />
            <span class="partial">Changes only</span>
          </Show>
          <Icon name="down" />
        </>
      }
    >
      {/* biome-ignore lint/a11y/useSemanticElements: A fieldset is no part of a menu. */}
      <div role="group" aria-label="Layout">
        <For each={layouts}>
          {(one) => (
            <MenuChoice
              one
              chosen={one === layout()}
              icon={one.icon}
              keys={"keys" in one ? one.keys : undefined}
              choose={one.run}
            >
              {one.name}
            </MenuChoice>
          )}
        </For>
      </div>
      {/* biome-ignore lint/a11y/useSemanticElements: A fieldset is no part of a menu. */}
      <div role="group" aria-label="Lines shown">
        <MenuChoice
          one
          chosen={!props.now.changes}
          icon="whole"
          choose={() => props.changes(false)}
        >
          Whole file
        </MenuChoice>
        <MenuChoice
          one
          chosen={props.now.changes}
          icon="changes"
          keys="changes_only"
          choose={() => props.changes(true)}
        >
          Changes only
        </MenuChoice>
      </div>
      <div role="none">
        <MenuChoice
          chosen={props.wrap}
          icon="wrap"
          keys="wrap"
          choose={props.toggleWrap}
        >
          Wrap lines
        </MenuChoice>
      </div>
    </Menu>
  );
}
