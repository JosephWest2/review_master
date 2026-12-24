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
