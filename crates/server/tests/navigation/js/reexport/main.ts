// entry: js.imp.reexport
//
// A barrel file re-exports what other modules export. An import from the
// barrel, or from a module that re-exports the barrel, should jump to the
// declaration at the end of the chain.
import { alpha, beta, gamma, Delta, Eps, looped, shared, internal } from "./api";
import * as lib from "./lib";

export const a = alpha();
//               ^ jump alpha

export const b = beta();
//               ^ jump beta

// `export { default as gamma } from "./b"`
export const g = gamma();
//               ^ jump gamma

// `import { Delta } from "./d"; export { Delta };`
export const d = new Delta();
//                   ^ jump Delta

// `export type { Epsilon as Eps } from "./e"`
export let e: Eps;
//            ^ jump Epsilon

// The re-exports form a cycle, which ends.
export const l = looped();
//               ^ jump looped

// Two star exports supply `shared`. JavaScript exports neither, so the
// reader gets both to choose from.
export const s = shared();
//               ^ list shared-a, shared-c

// The barrel does not export `internal`: a list, never a jump.
export const i = internal();
//               ^ list internal

// A namespace import of the barrel.
export const n = lib.alpha();
//                   ^ jump alpha
