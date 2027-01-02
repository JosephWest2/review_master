import { fileURLToPath } from "node:url";
import { runnerImport } from "vite";

/**
 * A new copy of a module in `client/src`. It starts no server: each server
 * writes to the same folder, which can fail while the test files run side by side.
 */
export async function load(path) {
  const file = fileURLToPath(new URL(`../src/${path}`, import.meta.url));
  return (await runnerImport(file)).module;
}
