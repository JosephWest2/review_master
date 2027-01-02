// Says what "make demo" lacks on this machine before it builds anything.
import { existsSync } from "node:fs";

const chrome =
  process.platform === "darwin"
    ? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
    : "/opt/google/chrome/chrome";
if (!existsSync(chrome)) {
  console.error(`make demo needs Google Chrome at ${chrome}.`);
  process.exitCode = 1;
}
