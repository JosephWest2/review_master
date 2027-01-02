// entry: js.imp.reexport-cycle-named
//
// `lost/a` gets `b` through `export *` from `lost/b`, which re-exports
// `lost/a`'s own `a` as `b`. TypeScript finds `a`. Looked up through
// `lost/b` first, then through `lost/a`, the start of the cycle, where the
// reader gets nothing whichever module was looked up first.
import { b as lostViaB } from "./lost/b";
import { b as lostB } from "./lost/a";

export const lb = lostViaB;
//                ^ jump lost-a

export const la = lostB;
//                ^ jump lost-a; known failure: gets nothing
