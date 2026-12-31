// Says what "make demo" lacks on this machine before it builds anything.
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";

const chrome =
  process.platform === "darwin"
    ? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
    : "/opt/google/chrome/chrome";
const encoders = () =>
  spawnSync("ffmpeg", ["-hide_banner", "-encoders"], { encoding: "utf8" }).stdout ?? "";
const missing = [];
if (!existsSync(chrome)) missing.push(`Google Chrome at ${chrome}`);
if (!process.env.REHEARSE && !encoders().includes("libx264"))
  missing.push('ffmpeg with libx264 ("apt install ffmpeg" or "brew install ffmpeg")');
if (missing.length) {
  console.error(`make demo needs ${missing.join(" and ")}.`);
  process.exitCode = 1;
}
