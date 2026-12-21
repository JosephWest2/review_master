// entry: ts.mem.namespace-members
// The name after a dot in a type is a member of what precedes the dot.
import * as n from "./n";
import * as ext from "some-package";
interface Foo { local: true }
let f: n.Foo;
//       ^ jump foo
export namespace Converter {
  export function from(c: ext.Converter) { return c; }
  //                          ^ outside
}

// A namespace is not a type: a bare type name skips it.
interface Shape {}
//        ^ def shape
export namespace Outer {
  export namespace Shape { export const k = 1; }
  let s: Shape;
  //     ^ jump shape
}

// An import names the package's export, never the namespace here.
import { Loc as MainLoc } from "some-package";
//       ^ outside
export namespace Loc { export function from(l: MainLoc) { return l; } }

// So does one that another import binds.
import { Abstract as Remote } from "some-package";
//       ^ outside
import Abstract from "./abstract";
import { Progress as MainProgress } from "./n";
//       ^ nothing; known failure: gets list
export namespace Progress { export const p = 1; }

// A namespace merges with a declaration in its own scope only.
export interface Presentation { a: number }
namespace Command {
  export namespace Presentation { export function from() { return 1; } }
  //               ^ def presentation
  const pr = Presentation.from();
  //         ^ jump presentation
}
