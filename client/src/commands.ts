export interface Command {
  name: string;
  key?: string;
  run: () => void;
  enabled?: boolean;
}

export function dispatch(commands: Command[], event: KeyboardEvent) {
  if (
    event.defaultPrevented ||
    event.isComposing ||
    (event.target instanceof HTMLElement &&
      (event.target.matches("textarea,input,select") ||
        event.target.isContentEditable))
  )
    return;
  const key = [
    event.altKey && "Alt",
    (event.metaKey || event.ctrlKey) && "Ctrl",
    event.shiftKey && event.key !== "?" && "Shift",
    event.key.length === 1 ? event.key.toLowerCase() : event.key,
  ]
    .filter(Boolean)
    .join("-");
  const command = commands.find((c) => c.key === key && c.enabled !== false);
  if (!command) return;
  event.preventDefault();
  command.run();
}
