// Ask the indexer's compiler to resolve JSONC, package extends and references.
// Hash bytes here, before the indexer runs, including configs outside Git.
const fs = require("node:fs");
const path = require("node:path");
const ts = require("node:module").createRequire(process.argv[1])("typescript");
const inputs = Object.create(null);
function configIO(file, action) {
  try { return action(file); }
  catch (e) { throw new Error(`TypeScript configuration ${file}: ${e.message}`); }
}
const host = {
  ...ts.sys,
  onUnRecoverableConfigFileDiagnostic() {},
  readFile(name) {
    const file = path.resolve(name);
    inputs[file] = ts.sys.fileExists(file)
      ? require("node:crypto").createHash("sha256").update(configIO(file, fs.readFileSync)).digest("hex")
      : "";
    return ts.sys.readFile(file);
  },
};
const seen = new Set();
function visit(name) {
  if (seen.has(name)) return;
  seen.add(name);
  const config = ts.getParsedCommandLineOfConfigFile(name, {}, host);
  const missing = config?.errors.find((e) => e.code === 5083 || e.code === 6053);
  if (missing) {
    const message = ts.flattenDiagnosticMessageText(missing.messageText, " ");
    console.error(`${name} extends an unavailable configuration. Error TS${missing.code}: ${message}`);
    process.exit(1);
  }
  for (const ref of config?.projectReferences ?? []) visit(ts.resolveProjectReferencePath(ref));
}
visit(path.resolve(fs.existsSync("tsconfig.json") ? "tsconfig.json" : "jsconfig.json"));
configIO(process.env.RVW_CONFIGS, (file) => fs.writeFileSync(file, JSON.stringify(inputs)));
