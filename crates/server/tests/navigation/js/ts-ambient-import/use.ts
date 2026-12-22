// entry: ts.mem.namespace-members
import { C as Here } from "pkg";
//       ^ jump c
import { C as There } from "other";
//       ^ outside
import { Item as Public } from "implicit";
//       ^ jump item
import { Item as Private } from "explicit";
//       ^ outside
import { live as value } from "runtime";
//       ^ jump live
declare module "other" { interface C {} }
import { kept } from "mixed";
//       ^ jump kept
