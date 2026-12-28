// One failed check inside Pyright ends the whole index. Leave out the file it
// happened in, as Pyright's own checker does, and go on with the next.
const { Module } = require("node:module");
const compile = Module.prototype._compile;
Module.prototype._compile = function (code, file, ...rest) {
  if (file.endsWith("scip-python.js"))
    code = code.replace(
      /throw\{currentFilepath:(\w+)\.getFilePath\(\),error:(\w+)\}/,
      "{console.log(`Left out ${$1.getFilePath()}: ${$2}`);return}",
    )
      // include says what Pyright checks, often without the tests, though it
      // answers in other files too. Add those that Git saves and exclude
      // allows. The settings that extends brings are not read, so with those
      // it is not known what exclude says.
      .replace(/(\w+)\.initializeFromJson\((\w+),/, "$1.partial=$2.include&&!$2.extends,$&")
      .replace(
        /(\w+\.matchFiles)\((this\.pyrightConfig)\.include,\2\.exclude\)/,
        "[...$&,...process.rvwSaved($2)]",
      );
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
