// entry: js.imp.reexport
//
// Re-exports that form a cycle. A name that two `export *` supply is a list
// whichever module was looked up first. TypeScript finds no declaration for
// it. Each case is looked up through the start of its cycle first.
import { b as twoB } from "./two/a";
import { b as twoViaB } from "./two/b";
import { b as listB } from "./list/a";
import { b as listViaB } from "./list/b";
import { b as threeB } from "./three/a";
import { b as threeViaC } from "./three/c";
import { a as harmlessA, bb as harmlessBb } from "./harmless/a";
import { a as harmlessViaB } from "./harmless/b";

// `two/b` exports `two/a`'s `a` as `b`, and `two/c` exports its own `b`.
export const t = twoB;
//               ^ list two-c

// Through `two/b` alone, `b` is `two/a`'s `a`.
export const tb = twoViaB;
//                ^ jump two-a

// The same with an export list that names an import.
export const l = listB;
//               ^ list list-c

export const lb = listViaB;
//                ^ jump list-a

// A cycle of three modules.
export const h = threeB;
//               ^ list three-d

export const hc = threeViaC;
//                ^ jump three-a

// A cycle of `export *` alone loses nothing.
export const x = harmlessA;
//               ^ jump harmless-a

export const y = harmlessBb;
//               ^ jump harmless-bb

export const z = harmlessViaB;
//               ^ jump harmless-a

