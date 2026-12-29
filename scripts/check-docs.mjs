// Fails when a page of the documents is too long to read. AGENTS.md says why.
import { readdirSync, readFileSync } from "node:fs";

const pages = readdirSync("docs", { recursive: true })
  .filter((name) => name.endsWith(".md"))
  .map((name) => `docs/${name}`);
for (const page of ["AGENTS.md", ...pages.sort()]) {
  const text = readFileSync(page);
  const lines = text.toString().trimEnd().split("\n").length;
  if (lines <= 250 && text.length <= 20_000) continue;
  console.error(
    `${page} has ${lines} lines and ${text.length} bytes, over 250 lines or 20000 bytes. ` +
      "Remove something of less use. Do not split the page to make room.",
  );
  process.exitCode = 1;
}
