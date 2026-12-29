// Runs only inside the sandboxed drawing frame. The parent receives pixels,
// never generated markup, active links or Mermaid event handlers.
const renderer = globalThis.mermaid;
const secure = Object.keys(renderer.mermaidAPI.defaultConfig);
const dark = {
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
  textColor: "#dae3f3",
  clusterBkg: "#191f2b",
  clusterBorder: "#414d66",
};
const light = {
  primaryColor: "#dce8fb",
  primaryTextColor: "#1b2942",
  primaryBorderColor: "#5b7fbd",
  lineColor: "#4a6288",
  secondaryColor: "#d5eeea",
  secondaryTextColor: "#12403b",
  secondaryBorderColor: "#4d8c86",
  tertiaryColor: "#eef1f6",
  tertiaryTextColor: "#25334a",
  tertiaryBorderColor: "#a3b1c8",
  textColor: "#25334a",
  clusterBkg: "#f3f5f9",
  clusterBorder: "#b0bccf",
};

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

// The colours follow the ground of the page.
function configure(ground) {
  const rgb = drawn(ground);
  const base = luminance(rgb) > 0.18 ? light : dark;
  const paper = `#${rgb.map((v) => v.toString(16).padStart(2, "0")).join("")}`;
  renderer.initialize({
    startOnLoad: false,
    securityLevel: "strict",
    secure,
    suppressErrorRendering: true,
    look: "classic",
    theme: "base",
    themeVariables: {
      ...base,
      darkMode: base === dark,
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
// Where that cannot be read on it, the label is dark or light instead.
function fitLabels(svg, ground) {
  document.body.append(svg);
  for (const box of svg.querySelectorAll(".node, .cluster")) {
    const shape = box.querySelector("rect, polygon, circle, ellipse, path");
    const fill = shape && getComputedStyle(shape).fill;
    if (!fill || !CSS.supports("color", fill)) continue;
    const under = luminance(drawn(ground, fill));
    for (const text of box.querySelectorAll("text, tspan")) {
      const own = luminance(drawn(ground, fill, getComputedStyle(text).fill));
      if (contrast(own, under) >= 3) continue;
      const color = contrast(0, under) > contrast(1, under) ? "#000" : "#fff";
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

async function draw({ source, ground }) {
  const { primaryTextColor } = configure(ground);
  const { svg } = await renderer.render("chart", source);
  // Mermaid emits xlink references for some nodes without declaring that
  // prefix. Supply the namespace while parsing the self-contained image.
  const node = new DOMParser().parseFromString(
    `<root xmlns:xlink="http://www.w3.org/1999/xlink">${svg}</root>`,
    "image/svg+xml",
  ).documentElement.firstElementChild;
  if (node.getAttribute("aria-roledescription") === "journey")
    fitJourney(node, primaryTextColor);
  fitLabels(node, ground);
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
