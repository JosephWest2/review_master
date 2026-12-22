// entry: ts.mem.namespace-members
import { N, Base, Color, K, Foo, E, Q, Order, Svc, P } from "./n";
//          ^ jump base
import * as ns from "./n";
import type { Color as TC } from "./n";
import { Ambient, y, deep } from "./n";
import Abstract from "./abstract";
const a = N.x;
//        ^ jump n
//          ^ jump x
class D extends Base { go() {} }
//              ^ jump base
const c = Color.Red;
//              ^ jump red
const k = K.Red;
//          ^ jump k-red; known failure: gets list k-red, red
const b = N.f() + N.Inner.y + ns.N.x;
//          ^ jump f
//                        ^ jump y
//                                 ^ jump x
let t: TC.Red;
//        ^ jump red
const hide = N.hidden;
//             ^ nothing
new Foo();
//  ^ jump foo
const m = Foo.x + E.parse(E.A);
//            ^ jump foo-x
//                  ^ jump e-parse
//                          ^ jump e-a
const e: E = E.A;
//       ^ jump e
const q = Q.Q.x;
//            ^ jump q-x
function shadow(Color: { Red: number }) { return Color.Red; }
//                       ^ def shadow-red
//                                                     ^ jump shadow-red; known failure: gets list shadow-red, k-red, red
const ak = Ambient.k;
//                 ^ jump ambient-k
// The module does not export a namespace's members.
const outside = y + deep;
//              ^ nothing
//                  ^ nothing
class Concrete extends Abstract {}
//                     ^ jump abstract
// An enum member is not a bare name: `Error` stays the built-in.
export enum Events { Error = "error" }
throw new Error();
//        ^ outside
const o = Order.First;
//        ^ jump order
const sl = Svc.label;
//             ^ nothing
const py = P.y;
//           ^ nothing
function own(Order: number) { return Order; }
//           ^ def own-order
//                                   ^ jump own-order
// Through a barrel that may also export what a package does.
import { N as BN } from "./barrel";
const bx = BN.x;
//            ^ list x
// A require in another function is out of scope.
function load() { const lib = require("./n").Color; }
const unrelated = lib.Red;
//                    ^ list red
