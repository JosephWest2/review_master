import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { type CSSOptions, defineConfig } from "vite";
import solid from "vite-plugin-solid";

type Inline = Exclude<CSSOptions["postcss"], string | undefined>;
type Postcss = Extract<
  NonNullable<Inline["plugins"]>[number],
  { postcssPlugin: string }
>;

// The drawing frame has an opaque origin. It needs no network access, even to
// load its own code. Hash exactly the static script the HTML parser will see.
function diagramPage() {
  const script = [
    "node_modules/mermaid/dist/mermaid.min.js",
    "src/diagram-frame.js",
  ]
    .map((file) => readFileSync(new URL(file, import.meta.url), "utf8"))
    .join("\n")
    .replace(/\r\n?/g, "\n");
  if (/<\/script/i.test(script))
    throw new Error("Unexpected script delimiter in Mermaid");
  const hash = createHash("sha256").update(script).digest("base64");
  return {
    html: `<!doctype html><meta charset="utf-8"><body><script>${script}</script>`,
    policy: `default-src 'none'; frame-ancestors 'self'; sandbox allow-scripts; base-uri 'none'; form-action 'none'; script-src 'sha256-${hash}'; style-src 'unsafe-inline'; img-src blob:`,
  };
}

// Everything of the app's goes into a layer, so that any rule in a person's own
// stylesheet, which is in none, wins over it. See lines.css for its own.
const appLayer: Postcss = {
  postcssPlugin: "app-layer",
  OnceExit(root, { AtRule }) {
    const rules = root.nodes.filter(
      (node) =>
        node.type !== "atrule" ||
        !["charset", "import", "font-face", "property"].includes(node.name),
    );
    const params = root.source?.input.file?.endsWith("/lines.css") ? "" : "app";
    const layer = new AtRule({ name: "layer", params });
    root.append(layer);
    layer.append(rules);
  },
};

export default defineConfig({
  css: { postcss: { plugins: [appLayer] } },
  plugins: [
    solid(),
    {
      name: "diagram-frame",
      generateBundle() {
        const { html, policy } = diagramPage();
        this.emitFile({
          type: "asset",
          fileName: "diagram.html",
          source: html,
        });
        this.emitFile({
          type: "asset",
          fileName: "diagram.csp",
          source: policy,
        });
      },
      configureServer(server) {
        server.middlewares.use("/diagram.html", (_request, response) => {
          const { html, policy } = diagramPage();
          response.setHeader("Content-Security-Policy", policy);
          response.setHeader("Content-Type", "text/html");
          response.end(html);
        });
      },
    },
    {
      // External SVG references can reload on every virtualized tree page.
      // Share one set of drawings across all rows and both reader modes.
      name: "file-icons",
      transformIndexHtml(html) {
        const icons = readFileSync(
          new URL("./src/symbols.svg", import.meta.url),
          "utf8",
        );
        if (!icons.startsWith("<svg"))
          throw new Error(
            "Missing Symbols icons. Run git lfs pull before building.",
          );
        return html.replace("<body>", () => `<body>\n${icons}`);
      },
    },
  ],
});
