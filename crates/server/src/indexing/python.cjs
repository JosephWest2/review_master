// One failed check inside Pyright ends the whole index. Leave out the file it
// happened in, as Pyright's own checker does, and go on with the next.
const { Module } = require("node:module");
// scip-python gives all names from one "import *" the symbol of the first of
// them. Go on to what each one is.
function named(visitor, declaration) {
  const { node } = declaration;
  if (!node?.isWildcardImport) return declaration;
  const found = visitor.evaluator.resolveAliasDeclaration(declaration, true, true);
  // A module (node type 36) has no name of its own, and outside the project
  // scip-python names a type better than a place.
  if (found?.node && found.node.nodeType !== 36 && visitor.getPackageInfo(found.node, found.moduleName))
    return found;
  visitor.globalSymbols.delete(node.id);
  visitor.documentSymbols.delete(node.id);
  return declaration;
}
const compile = Module.prototype._compile;
Module.prototype._compile = function (code, file, ...rest) {
  if (file.endsWith("scip-python.js"))
    code = `${code.replace(/emitDeclaration\((\w+),(\w+)\)\{/, "$&$2=named(this,$2);")}\n${named}`;
  if (file.endsWith("scip-python.js"))
    code = code.replace(
      /throw\{currentFilepath:(\w+)\.getFilePath\(\),error:(\w+)\}/,
      "{console.log(`Left out ${$1.getFilePath()}: ${$2}`);return}",
    );
  return compile.call(this, code, file, ...rest);
};

// Pyright starts Python only to ask where its packages are and its version.
// For an environment that nobody made active, this is the answer to both, and
// nothing that may have come with the repository runs. The only other program
// is Git, for the version of a project that names none.
const answer = process.env.RVW_PYTHON;
if (answer) {
  const programs = require("node:child_process");
  const { execSync } = programs;
  for (const start of ["exec", "execFile", "fork", "spawn", "spawnSync"])
    programs[start] = (program) => {
      throw Error(`Review Master does not run ${program}`);
    };
  programs.execFileSync = (python, [flag]) =>
    flag === "-c" ? answer : programs.spawnSync(python);
  programs.execSync = (line) =>
    line === "git rev-parse HEAD" ? execSync(line) : programs.spawnSync(line);
}
