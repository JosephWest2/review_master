// One failed check inside Pyright ends the whole index. Leave out the file it
// happened in, as Pyright's own checker does, and go on with the next.
const { Module } = require("node:module");
const compile = Module.prototype._compile;
Module.prototype._compile = function (code, file, ...rest) {
  if (file.endsWith("scip-python.js"))
    code = code.replace(
      /throw\{currentFilepath:(\w+)\.getFilePath\(\),error:(\w+)\}/,
      "{console.log(`Left out ${$1.getFilePath()}: ${$2}`);return}",
    );
  return compile.call(this, code, file, ...rest);
};

// Pyright starts Python only to ask where its packages are and its version.
// For an environment that nobody made active, this is the answer to both, and
// nothing that may have come with the repository runs.
const answer = process.env.RVW_PYTHON;
if (answer) require("node:child_process").execFileSync = () => answer;
