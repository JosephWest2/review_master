// entry: ts.mem.namespace-members
import { A } from "./lib";
import * as ns from "./lib";
A.B.deep;
//  ^ jump deep
let a: A.B.Deep;
//         ^ jump deep-type
let b: ns.C.D.Kind;
//            ^ jump c-kind
declare module "x.y" { namespace P.Q { type T = 1 } type U = P.Q.T }
//                                          ^ def t
//                                                               ^ jump t
import { E as Outer, F as Inner } from "both";
//       ^ jump e
//                   ^ nothing
