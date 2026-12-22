// Ask the indexer's compiler to resolve JSONC, package extends and references.
// Hash bytes here, before the indexer runs, including configs outside Git.
const fs = require("node:fs");
const path = require("node:path");
const ts = require("node:module").createRequire(process.argv[1])("typescript");
const inputs = Object.create(null);
const host = {
  ...ts.sys,
  onUnRecoverableConfigFileDiagnostic() {},
  readFile(name) {
    const file = path.resolve(name);
    inputs[file] = ts.sys.fileExists(file)
      ? require("node:crypto").createHash("sha256").update(fs.readFileSync(file)).digest("hex")
      : "";
    return ts.sys.readFile(file);
  },
};
const seen = new Set();
function visit(name) {
  if (seen.has(name)) return;
  seen.add(name);
  const config = ts.getParsedCommandLineOfConfigFile(name, {}, host);
  for (const ref of config?.projectReferences ?? []) visit(ts.resolveProjectReferencePath(ref));
}
visit(path.resolve(fs.existsSync("tsconfig.json") ? "tsconfig.json" : "jsconfig.json"));
fs.writeFileSync(process.env.RVW_CONFIGS, JSON.stringify(inputs));
