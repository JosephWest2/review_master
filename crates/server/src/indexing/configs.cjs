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
// Directories whose own configuration is compiled, and the configuration
// directory each file is compiled with.
const own = new Set();
const claimed = new Map();
const nearest = new Map();
function configured(dir) {
  if (!nearest.has(dir)) {
    const found = ["tsconfig.json", "jsconfig.json"].some((f) => fs.existsSync(path.join(dir, f)));
    const up = path.dirname(dir);
    nearest.set(dir, found ? dir : up === dir ? undefined : configured(up));
  }
  return nearest.get(dir);
}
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
  // The indexer passes over a configuration with errors other than having
  // no files. It takes references first, and each file once.
  if (!config || config.errors.some((e) => e.code !== 18003)) return;
  for (const ref of config.projectReferences ?? []) visit(ts.resolveProjectReferencePath(ref));
  const dir = path.dirname(name);
  if (["tsconfig.json", "jsconfig.json"].includes(path.basename(name))) own.add(dir);
  for (const file of config.fileNames) if (!claimed.has(file)) claimed.set(file, dir);
}
visit(process.env.RVW_CONFIG);
// With options from above, the indexer does not follow the references there.
const followed = path.dirname(process.env.RVW_CONFIG) === process.cwd();
const report = { files: inputs, configured: [], elsewhere: [] };
if (followed) {
  report.configured = [...own];
  // Such as tests that a package leaves out and the root takes in.
  for (const [file, dir] of claimed) {
    const at = configured(path.dirname(path.resolve(file)));
    if (at !== dir && own.has(at)) report.elsewhere.push(path.resolve(file));
  }
}
configIO(process.env.RVW_CONFIGS, (file) => fs.writeFileSync(file, JSON.stringify(report)));
