// entry: js.imp.default-import-relative
//
// A default import takes whatever the module exports as `default`, under
// any local name. The reader should jump to that declaration.
import make from "./make";
import assemble from "./build.js";
import View from "./widget";
import { default as named } from "./make";
import anonymous from "./anonymous";
import { helper } from "./make";

export const made = make();
//                  ^ jump make; known failure: gets list make

// `export default build;` exports a declaration by name.
export const built = assemble();
//                   ^ jump build; known failure: gets nothing

export const view = new View();
//                      ^ jump Widget; known failure: gets nothing

export const again = named();
//                   ^ jump make; known failure: gets nothing

// An anonymous default has no declaration: the module is the answer.
export const value = anonymous();
//                   ^ jump anonymous.js; known failure: gets nothing

// Control: a named import from the same module.
export const help = helper();
//                  ^ jump helper

// A local declaration hides the import.
export function shadow() {
  function make() {}
  //       ^ def inner-make
  return make();
  //     ^ jump inner-make
}
