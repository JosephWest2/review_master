// entry: js.imp.default-import-relative
//
// `export default function make` exports `make` only as the default, so a
// named import of it binds nothing: a list, not a jump.
import { make } from "./make";

export const made = make();
//                  ^ list make
