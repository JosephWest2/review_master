// Runs only inside the sandboxed drawing frame. The parent receives pixels,
// never generated markup, active links or Mermaid event handlers.
const renderer = globalThis.mermaid;
const secure = Object.keys(renderer.mermaidAPI.defaultConfig);
// The colour as it is drawn, whatever way it is written in. One that lets the ground
// through is mixed with it.
const pixel = new OffscreenCanvas(1, 1).getContext("2d", {
  willReadFrequently: true,
});
function drawn(...colors) {
  pixel.clearRect(0, 0, 1, 1);
  for (const color of colors) {
    pixel.fillStyle = color;
    pixel.fillRect(0, 0, 1, 1);
  }
  return [...pixel.getImageData(0, 0, 1, 1).data.slice(0, 3)];
}
function luminance(rgb) {
  const [r, g, b] = rgb.map((v) =>
    v <= 10 ? v / 3294.6 : ((v / 255 + 0.055) / 1.055) ** 2.4,
  );
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
const contrast = (a, b) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);

// The colours are those of the page's scheme, in shares on its ground.
function configure({ ground, ink, strong, blue, green, red, amber }) {
  const paint = (color, share) => {
    const over = drawn(ground);
    const own = drawn(ground, color);
    const mixed = own.map((v, i) =>
      Math.round(over[i] + ((v - over[i]) * share) / 100),
    );
    return `#${mixed.map((v) => v.toString(16).padStart(2, "0")).join("")}`;
  };
  const paper = paint(ground, 100);
  const text = paint(strong, 100);
  const base = {
    primaryColor: paint(blue, 20),
    primaryTextColor: text,
    primaryBorderColor: paint(blue, 65),
    lineColor: paint(ink, 75),
    secondaryColor: paint(green, 16),
    secondaryTextColor: text,
    secondaryBorderColor: paint(green, 55),
    tertiaryColor: paint(ink, 8),
    tertiaryTextColor: text,
    tertiaryBorderColor: paint(ink, 35),
    textColor: text,
    clusterBkg: paint(ink, 5),
    clusterBorder: paint(ink, 30),
    // Mermaid has fixed colours for these.
    noteBkgColor: paint(amber, 18),
    noteTextColor: text,
    noteBorderColor: paint(amber, 55),
    sequenceNumberColor: paper,
    critBkgColor: paint(red, 25),
    critBorderColor: paint(red, 65),
    doneTaskBkgColor: paint(ink, 15),
    doneTaskBorderColor: paint(ink, 45),
    todayLineColor: paint(red, 100),
  };
  renderer.initialize({
    startOnLoad: false,
    securityLevel: "strict",
    secure,
    suppressErrorRendering: true,
    look: "classic",
    theme: "base",
    themeVariables: {
      ...base,
      darkMode: luminance(drawn(ground)) <= 0.18,
      background: paper,
      edgeLabelBackground: paper,
    },
    themeCSS: ".edgeLabel rect { opacity: 1 !important; }",
    htmlLabels: false,
    // Journey otherwise embeds HTML even with htmlLabels disabled. Keep actor
    // names intact up to the image limit instead of hyphenating the legend.
    journey: {
      textPlacement: "tspan",
      maxLabelWidth: 8192,
      taskFontFamily: "system-ui, sans-serif",
      taskFontSize: 16,
      titleFontFamily: "system-ui, sans-serif",
      titleFontSize: "24px",
      titleColor: base.primaryTextColor,
    },
    fontFamily: "system-ui, sans-serif",
    maxEdges: 256,
    maxTextSize: 16_384,
  });
  return base;
}

// A source that gives a box a fill of its own often leaves out the colour of the text.
// Where a label cannot be read on what is drawn under it, it is dark or light instead.
// One at the end of a line with a marker, like the circle of a step's number, is on
// something that is not measured here, and stays as Mermaid has it.
function fitLabels(svg, ground) {
  document.body.append(svg);
  const shapes = [];
  const marked = [];
  for (const node of svg.querySelectorAll(
    "text, rect, polygon, circle, ellipse, path, line, polyline",
  )) {
    const { fill, fillOpacity, opacity, markerStart, markerEnd } =
      getComputedStyle(node);
    const box = node.getBoundingClientRect();
    if (node.localName !== "text") {
      if (markerStart !== "none" || markerEnd !== "none")
        for (const at of [0, node.getTotalLength()])
          marked.push(
            node.getPointAtLength(at).matrixTransform(node.getScreenCTM()),
          );
      const share = 100 * fillOpacity * opacity;
      if (fill !== "none" && box.width)
        shapes.push({
          node,
          box,
          fill: `color-mix(in srgb, ${fill} ${share}%, transparent)`,
        });
      continue;
    }
    const inside = ({ x, y }) =>
      x > box.left && x < box.right && y > box.top && y < box.bottom;
    if (marked.some(inside)) continue;
    const x = (box.left + box.right) / 2;
    const y = (box.top + box.bottom) / 2;
    const under = [ground];
    for (const { node, box, fill } of shapes) {
      if (x < box.left || x > box.right || y < box.top || y > box.bottom)
        continue;
      const matrix = node.getScreenCTM()?.inverse();
      if (
        matrix &&
        node.isPointInFill(new DOMPoint(x, y).matrixTransform(matrix))
      )
        under.push(fill);
    }
    if (!under.every((color) => CSS.supports("color", color))) continue;
    const base = luminance(drawn(...under));
    for (const text of [node, ...node.querySelectorAll("tspan")]) {
      const own = drawn(...under, getComputedStyle(text).fill);
      if (contrast(luminance(own), base) >= 3) continue;
      const color = contrast(0, base) > contrast(1, base) ? "#000" : "#fff";
      text.style.setProperty("fill", color, "important");
    }
  }
  svg.remove();
}

// Journey's SVG labels use fixed boxes. Widen each task around its centre
// (including its score), and give the section above it the same extra space.
// Measure plain strings without inserting generated markup into the document.
function fitJourney(svg, color) {
  const ctx = document.createElement("canvas").getContext("2d");
  ctx.font = "16px system-ui, sans-serif";
  const extraWidth = (rect) => {
    const labels = Array.from(rect.parentElement.querySelectorAll("text"));
    // Only two lines fit above the score. Keep longer captions together on
    // one line and let the existing horizontal scroll expose the whole text.
    if (labels.length > 2) {
      labels[0].textContent = labels
        .map((label) => label.textContent)
        .join(" ");
      for (const line of labels.splice(1)) line.remove();
    }
    let width = 0;
    for (const label of labels) {
      // Mermaid's section class also applies the box fill to its text.
      label.style.fill = color;
      width = Math.max(width, ctx.measureText(label.textContent).width);
    }
    return Math.max(0, Math.ceil(width) + 24 - rect.width.baseVal.value);
  };
  const expand = (rect, offset, extra) => {
    const group = rect.parentElement;
    group.setAttribute("transform", `translate(${offset + extra / 2} 0)`);
    rect.x.baseVal.value -= extra / 2;
    rect.width.baseVal.value += extra;
  };

  const box = svg.viewBox.baseVal;
  let offset = 0;
  let section;
  let start = 0;
  let sectionExtra = 0;
  const finish = () => {
    if (section) expand(section, start, offset - start);
  };
  for (const rect of svg.querySelectorAll("rect.journey-section, rect.task")) {
    if (rect.classList.contains("journey-section")) {
      finish();
      section = rect;
      start = offset;
      sectionExtra = extraWidth(rect);
      continue;
    }
    // Mermaid accepts nonnumeric scores and emits an invalid face position.
    const y = rect.parentElement.querySelector(".face").cy.baseVal.value;
    if (!(y >= 300 && y <= 450)) throw new Error("Invalid journey score");
    box.height = Math.max(box.height, y + 20 - box.y);
    const extra = Math.max(extraWidth(rect), sectionExtra);
    sectionExtra = 0;
    expand(rect, offset, extra);
    offset += extra;
  }
  finish();
  const axis = svg.querySelector(":scope > line");
  axis.x2.baseVal.value += offset;
  box.width += offset;
  const title = svg.querySelector(":scope > text:not(.legend)");
  if (title) {
    ctx.font = "bold 24px system-ui, sans-serif";
    box.width = Math.max(
      box.width,
      title.x.baseVal[0].value +
        Math.ceil(ctx.measureText(title.textContent).width) +
        16,
    );
  }
}

async function draw({ source, colors }) {
  const { ground } = colors;
  const { primaryTextColor } = configure(colors);
  const { svg } = await renderer.render("chart", source);
  // Mermaid emits xlink references for some nodes without declaring that
  // prefix. Supply the namespace while parsing the self-contained image.
  const node = new DOMParser().parseFromString(
    `<root xmlns:xlink="http://www.w3.org/1999/xlink">${svg}</root>`,
    "image/svg+xml",
  ).documentElement.firstElementChild;
  if (node.getAttribute("aria-roledescription") === "journey")
    fitJourney(node, primaryTextColor);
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
  fitLabels(node, ground);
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
    typeof data?.source !== "string"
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
