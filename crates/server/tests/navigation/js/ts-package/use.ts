// entry: ts.mem.namespace-members
import * as ns from "pkg";
import { C } from "./lib.js";
let v: ns.C;
//        ^ jump c
let w: ns.Shape;
//        ^ list shape
