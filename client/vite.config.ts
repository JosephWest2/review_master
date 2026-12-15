import { readFileSync } from "node:fs";
import { defineConfig } from "vite";
import solid from "vite-plugin-solid";

export default defineConfig({
  plugins: [
    solid(),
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
