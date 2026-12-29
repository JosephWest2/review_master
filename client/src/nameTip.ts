// Let the browser time the tooltip. Track just the hovered name, including
// when scrolling or resizing moves either end across the panel edge.
export function nameTip(name: HTMLElement, path: string) {
  const panel = name.closest(".tree, .items");
  if (!panel) return;
  const observer = new ResizeObserver(update);
  const stop = () => {
    observer.disconnect();
    panel.removeEventListener("scroll", update);
    name.removeEventListener("pointerleave", stop);
  };
  function update() {
    if (!name.isConnected || !panel) return stop();
    const box = name.getBoundingClientRect();
    const left = panel.getBoundingClientRect().left;
    // The count of an item's ranges stays over the end of a long name.
    const count = name.closest(".item")?.querySelector(".fold");
    const right =
      count?.getBoundingClientRect().left ?? left + panel.clientWidth;
    if (box.left < left || box.right > right) name.title = path;
    else name.removeAttribute("title");
  }
  update();
  observer.observe(panel);
  observer.observe(name);
  panel.addEventListener("scroll", update);
  name.addEventListener("pointerleave", stop);
}
