// Runs only inside the sandboxed drawing frame. The parent receives pixels,
// never generated markup, active links or Mermaid event handlers.
const renderer = globalThis.mermaid;
renderer.startOnLoad = false;
const options = {
  startOnLoad: false,
  securityLevel: "strict",
  secure: Object.keys(renderer.mermaidAPI.defaultConfig),
  suppressErrorRendering: true,
  look: "classic",
  theme: "base",
  themeVariables: {
    darkMode: true,
    background: "#14171e",
    primaryColor: "#20314d",
    primaryTextColor: "#e3ebfa",
    primaryBorderColor: "#648aca",
    lineColor: "#95accf",
    secondaryColor: "#1a3837",
    secondaryTextColor: "#c8f2ea",
    secondaryBorderColor: "#467f80",
    tertiaryColor: "#1c2331",
    tertiaryTextColor: "#dee7f5",
    tertiaryBorderColor: "#425375",
    edgeLabelBackground: "#14171e",
    textColor: "#dae3f3",
    clusterBkg: "#191f2b",
    clusterBorder: "#414d66",
  },
  themeCSS: ".edgeLabel rect { opacity: 1 !important; }",
  htmlLabels: false,
  fontFamily: "system-ui, sans-serif",
  maxEdges: 256,
  maxTextSize: 16_384,
};

async function draw(source) {
  // Dagre starts quickly, but it can merge self-loops and lose edges
  // to enclosing groups. Inspect the parsed endpoints, including chains
  // and labelled nodes. Other diagrams keep their own layout.
  renderer.initialize({ ...options });
  if (/^\s*(?:flowchart|graph)\b/i.test(source)) {
    const { db, type } = await renderer.mermaidAPI.getDiagramFromText(source);
    if (
      type === "flowchart-v2" &&
      !db.getSubGraphs().length &&
      !db.getEdges().some(({ start, end }) => start === end)
    )
      renderer.initialize({ ...options, layout: "dagre" });
  }
  const { svg } = await renderer.render("chart", source);
  // Mermaid emits xlink references for some nodes without declaring that
  // prefix. Supply the namespace while parsing the self-contained image.
  const node = new DOMParser().parseFromString(
    `<root xmlns:xlink="http://www.w3.org/1999/xlink">${svg}</root>`,
    "image/svg+xml",
  ).documentElement.firstElementChild;
  const { width, height } = node.viewBox.baseVal;
  // Give small diagrams enough pixels for high-density screens, while
  // bounding the size of a single image even for very wide graphs.
  const scale = Math.min(
    2,
    8192 / Math.max(width, height),
    Math.sqrt(8_000_000 / (width * height)),
  );
  if (!(width > 0 && height > 0 && scale >= 1))
    throw new Error("Diagram too large");
  node.setAttribute("width", Math.ceil(width * scale));
  node.setAttribute("height", Math.ceil(height * scale));
  node.style.maxWidth = "none";
  const url = URL.createObjectURL(
    new Blob([new XMLSerializer().serializeToString(node)], {
      type: "image/svg+xml",
    }),
  );
  try {
    const image = new Image();
    image.src = url;
    await image.decode();
    const bitmap = await createImageBitmap(image);
    const label = Array.from(
      node.querySelectorAll(":scope > title, :scope > desc"),
      (e) => e.textContent,
    ).join(" ");
    return { bitmap, width, label };
  } finally {
    URL.revokeObjectURL(url);
  }
}

window.addEventListener("message", async ({ source, data, ports: [reply] }) => {
  if (
    source !== parent ||
    parent === window ||
    !reply ||
    typeof data !== "string"
  )
    return;
  try {
    const result = await draw(data);
    reply.postMessage(result, [result.bitmap]);
  } catch {
    reply.postMessage(null);
  } finally {
    reply.close();
  }
});
