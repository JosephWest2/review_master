// entry: ts.mem.namespace-members
import * as mongodb from "mongodb";
import { Collection } from "lib";
//       ^ jump collection
let a: mongodb.Collection;
//              ^ list other
class Box<Collection> { item!: mongodb.Collection }
//                                     ^ list other
function f<Collection>(v: mongodb.Collection) { return v }
//                                ^ list other
let d: mongodb.Types.Extensions.Args;
//             ^ outside
let e: mongodb.Types.Args;
//             ^ list types
namespace Extensions { export type Args = 1 }
//        ^ def extensions
let g: mongodb.Extensions.Args;
//             ^ list extensions
