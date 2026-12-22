// entry: ts.mem.namespace-members
import { A } from "pkg";
//       ^ outside
new A();
//  ^ outside
import { x } from "./lib";
//       ^ jump local
import { Augment } from "extra";
//       ^ outside
import { Z } from "Plain";
//       ^ outside
