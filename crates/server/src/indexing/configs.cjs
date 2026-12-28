// Ask the indexer's compiler to resolve JSONC, package extends and references.
// Hash bytes here, before the indexer runs, including configs outside Git.
const fs = require("node:fs");
const path = require("node:path");
const ts = require("node:module").createRequire(process.argv[1])("typescript");
// The indexer looks up a key of an object literal in the type that is expected
// there. A union has it only if each member does, as in "boolean | Options".
// Nothing else calls getDeclarations: a JSX attribute takes the first of
// "declarations", which could be the wrong one.
const type = ts.objectAllocator.getTypeConstructor().prototype;
const { getProperty } = type;
type.getProperty = function (name) {
  const found = getProperty.call(this, name);
  if (found || !this.isUnion()) return found;
  const all = this.types.flatMap((t) => getProperty.call(t, name)?.declarations ?? []);
  return all.length ? { getDeclarations: () => [...new Set(all)] } : undefined;
};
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
// The configurations the indexer compiles, and the one it takes each file with.
const used = new Map();
const claimed = new Map();
const nearest = new Map();
function closest(dir) {
  if (!nearest.has(dir)) {
    const names = ["tsconfig.json", "jsconfig.json"].map((f) => path.join(dir, f));
    const up = path.dirname(dir);
    nearest.set(dir, names.find((f) => fs.existsSync(f)) ?? (up === dir ? undefined : closest(up)));
  }
  return nearest.get(dir);
}
// Any other configuration reaches the indexer through extends, which leaves
// its references behind.
const given = process.env.RVW_CONFIG === path.join(process.cwd(), "tsconfig.json");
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
  const refs = given ? (config.projectReferences ?? []).map(ts.resolveProjectReferencePath) : [];
  refs.forEach(visit);
  used.set(name, { files: new Set(config.fileNames), refs });
  for (const file of config.fileNames) if (!claimed.has(file)) claimed.set(file, name);
}
visit(process.env.RVW_CONFIG);
// The configuration an editor takes a file with: this one, or the first it
// references that includes the file.
function owner(name, file, tried = new Set()) {
  const config = used.get(name);
  if (!config || tried.has(name)) return undefined;
  tried.add(name);
  if (config.files.has(file)) return name;
  for (const ref of config.refs) {
    const found = owner(ref, file, tried);
    if (found) return found;
  }
}
const report = { files: inputs, configured: [], elsewhere: [] };
for (const name of used.keys()) {
  const dir = path.dirname(name);
  if (closest(dir) === name) report.configured.push(dir);
}
// Such as tests that a package leaves out and the root takes in.
for (const [file, name] of claimed) {
  const own = closest(path.dirname(file));
  if (used.has(own) && owner(own, file) !== name) report.elsewhere.push(file);
}
configIO(process.env.RVW_CONFIGS, (file) => fs.writeFileSync(file, JSON.stringify(report)));
