// Says in which of these worktrees the indexer reads a file, for others to be
// left alone. Its first line there is enough.
{
  const fs = require("node:fs");
  const left = new Map(JSON.parse(process.env.RVW_WORKTREES ?? "[]").map((dir, at) => [dir, at]));
  const { readFileSync } = fs;
  fs.readFileSync = function (file, ...rest) {
    const data = readFileSync.call(this, file, ...rest);
    if (left.size && typeof file === "string") {
      const real = fs.realpathSync(file);
      for (const [dir, at] of left)
        if (real.startsWith(`${dir}/`)) {
          left.delete(dir);
          console.log(`Read in worktree ${at}`);
        }
    }
    return data;
  };
}
