// entry: ts.def.type-level-declarations
interface S<T> {
//          ^ def outer
  b: T extends Array<infer T> ? T : T;
//                         ^ def inner
//                         ^ jump inner
//                              ^ jump inner
//                                  ^ jump outer
  time: typeof globalThis extends { Instant: new() => infer T } ? T : unknown;
//                                                          ^ def time
//                                                          ^ jump time
//                                                                ^ jump time
  other<K>(): K;
  map<U, R>(): { [K in keyof U]: R };
//                ^ def key
//                ^ jump key
  keys: { [T in keyof S<number>]: T };
//         ^ def mapped
//                                ^ jump mapped
}
interface Constrained<V> {
//                    ^ def constraint
  value: V extends Array<infer W extends V> ? W : never;
  //                                     ^ jump constraint
}
interface Keys<U extends string> {
//             ^ def keys
  fields: { [P in U]: P };
  //              ^ jump keys
}
