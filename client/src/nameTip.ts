// Let the browser time the tooltip. A scrolled name can be clipped on either side.
export function nameTip(name: HTMLElement, path: string) {
  const panel = name.closest(".tree, .items");
  if (!panel) return;
  const box = name.getBoundingClientRect();
  const left = panel.getBoundingClientRect().left;
  if (box.left < left || box.right > left + panel.clientWidth)
    name.title = path;
  else name.removeAttribute("title");
}
