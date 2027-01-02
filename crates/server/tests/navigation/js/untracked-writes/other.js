// entry: js.mem.untracked-writes
//
// An alias holds only in the statement list it is declared in. Here
// `assign` is a local function that copies nothing onto lib, so lib.load
// is still the export.
const lib = require("./lib");
function setup() {
  const assign = Object.assign;
  return assign({}, lib);
}
function other() {
  function assign() {}
  assign(lib, { load() {} });
  lib.load();
  //  ^ jump original-load
}
