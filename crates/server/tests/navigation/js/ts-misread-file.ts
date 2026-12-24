// entry: ts.mem.namespace-members
// The grammar gives up on this file and leaves an error node as its root.
export declare namespace S { type Fields = {}; type K<F extends S.Fields> = F }
//                                ^ def fields
//                                                                ^ list fields
export interface S<Fields extends S.Fields> { f: Fields }
//                                  ^ list fields
export const f: {
  <A, E2>(a: A): (b: E2) => A
  <A, E2>(a: A, b: E2): A
} = dual(2, (a) => a) }} else (
