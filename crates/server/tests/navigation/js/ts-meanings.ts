// entry: ts.def.type-level-declarations
const T = 1;
//    ^ def value-t
type F<X> = X extends infer T ? typeof T : never;
//                          ^ def infer
//                          ^ jump infer
//                                     ^ jump value-t
const K = 1;
//    ^ def value-k
type M = { [K in "x"]: [typeof K, K] };
//          ^ def mapped
//                             ^ jump value-k
//                                ^ jump mapped
function test<T>(arg: T) { return T; }
//            ^ def generic
//                    ^ jump generic
//                                ^ jump value-t
declare const Lib: Lib.Shape;
//            ^ def merged
//            ^ jump merged
//                 ^ jump lib-namespace
declare namespace Lib { interface Shape {} }
//                ^ def lib-namespace
interface Named<out> { value: out }
//              ^ def valid
//                            ^ jump valid
function elsewhere() { enum Lib { Shadow } }
