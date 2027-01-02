// entry: js.imp.default-import-relative
//
// A default import takes whatever the module exports as `default`, under
// any local name. The reader should jump to that declaration.
import make from "./make";
import assemble from "./build.js";
import View from "./widget";
import Compiled from "./widget.js";
import { default as named } from "./make";
import anonymous from "./anonymous";
import { helper } from "./make";

export const made = make();
//                  ^ jump make

// `export default build;` exports a declaration by name.
export const built = assemble();
//                   ^ jump build

export const view = new View();
//                      ^ jump Widget

// `./widget.js` is what `widget.tsx` compiles to.
export const compiled = new Compiled();
//                          ^ jump Widget

export const again = named();
//                   ^ jump make

// An anonymous default has no declaration: the module is the answer.
export const value = anonymous();
//                   ^ jump anonymous.js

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

