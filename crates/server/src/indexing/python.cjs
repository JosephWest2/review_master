// One failed check inside Pyright ends the whole index. Leave out the file it
// happened in, as Pyright's own checker does, and go on with the next.
const { Module } = require("node:module");
// scip-python takes the first declaration of a name. For all names from one
// "import *" that is the symbol of the first of them, so go on to what each one
// is. Where an import and another declaration share a name, as DEBUG does in
// settings that begin with "from .base import *", the first is often the wrong
// one, and the parser answers.
function declared(visitor, node, declarations) {
  const { evaluator } = visitor;
  const IMPORT = 8;
  const owned = (d) => d?.node && visitor.getPackageInfo(d.node, d.moduleName);
  let [declaration] = declarations;
  const alias = declarations.find((d) => d.type === IMPORT && d.node);
  // The library's own, such as "path" in "os", is a name of its package.
  if (alias && owned(alias)) {
    // For "prod.DEBUG" Pyright gives the import alone, without the assignment.
    const scope = evaluator.lookUpSymbolRecursive(alias.node, node.value, false);
    const all = scope?.symbol.getDeclarations() ?? declarations;
    // "except ImportError: json = None" is a fallback for an import in its "try".
    const above = (n) => (n ? [n, ...above(n.parent)] : []);
    const tried = all.flatMap((d) => (d.type === IMPORT ? above(d.node) : []));
    const fallback = (d) =>
      above(d.node).some((n) => n.parent?.exceptClauses?.includes(n) && tried.includes(n.parent.trySuite));
    const choices = all.filter((d) => !fallback(d));
    const places = choices.map((d) =>
      d.type === IMPORT ? evaluator.resolveAliasDeclaration(d, true, true) : d,
    );
    // An imported module is known by its path.
    if (new Set(places.map((d) => (d?.type === IMPORT ? d.path : d?.node))).size > 1) {
      const own = choices.find(
        (d) => d.type !== IMPORT && (d.node === node || d.node === node.parent),
      );
      if (own) visitor.emitDeclaration(node, own);
      // Text on several lines is no name, but says that a list lacks some.
      let file = node;
      while (file.parent) file = file.parent;
      const last = file.statements.at(-1);
      const text = { start: 0, length: last.start + last.length };
      for (const d of places)
        if (d?.type !== IMPORT && owned(d) && (d === own || !choices.includes(d)))
          visitor.pushNewOccurrence(text, visitor.getScipSymbol(d.node));
      return true;
    }
    [declaration] = choices;
  }
  const { node: from } = declaration;
  if (from?.isWildcardImport) {
    const found = evaluator.resolveAliasDeclaration(declaration, true, true);
    // A module (node type 36) has no name of its own, and outside the project
    // scip-python names a type better than a place.
    if (found?.node?.nodeType !== 36 && owned(found)) declaration = found;
    else {
      visitor.globalSymbols.delete(from.id);
      visitor.documentSymbols.delete(from.id);
    }
  }
  return visitor.emitDeclaration(node, declaration);
}
const compile = Module.prototype._compile;
Module.prototype._compile = function (code, file, ...rest) {
  if (file.endsWith("scip-python.js")) {
    const mend = (text, by) => {
      if (!text.test(code)) console.log("python.cjs does not fit this scip-python");
      code = code.replace(text, by);
    };
    // In "from a import x" the name is that of this import, also after another.
    mend(
      /(getDeclarationsForNameNode\((\w+)\.name\);if\((\w+)\)\{const \w+=)\3\[0\]/,
      "$1$3.find((d)=>d.node===$2)??$3[0]",
    );
    mend(
      /const (\w+)=(\w+)\[0\];return this\.emitDeclaration\((\w+),\1\)/,
      "return declared(this,$3,$2)",
    );
    mend(
      /throw\{currentFilepath:(\w+)\.getFilePath\(\),error:(\w+)\}/,
      "{console.log(`Left out ${$1.getFilePath()}: ${$2}`);return}",
    );
    // include says what Pyright checks, often without the tests, though it
    // answers in other files too. Add those that Git saves and exclude
    // allows. The settings that extends brings are not read, so with those
    // it is not known what exclude says.
    mend(/(\w+)\.initializeFromJson\((\w+),/, "$1.partial=$2.include&&!$2.extends,$&");
    mend(
      /(\w+\.matchFiles)\((this\.pyrightConfig)\.include,\2\.exclude\)/,
      "[...$&,...process.rvwSaved($2)]",
    );
    code += `\n${declared}`;
  }
  return compile.call(this, code, file, ...rest);
};

process.rvwSaved = ({ partial, exclude }) => {
  const list = process.env.RVW_PYTHON_FILES;
  if (!partial || !list) return [];
  return JSON.parse(require("node:fs").readFileSync(list, "utf8"))
    .map((name) => require("node:path").resolve(name))
    .filter((file) => !exclude.some((e) => e.regExp.test(file)));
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
