// entry: ts.mem.namespace-members
export namespace A.B { export const deep = 1; export interface Deep { a: 1 } }
//                                  ^ def deep
//                                                              ^ def deep-type
export declare module C.D { type Kind = 1 }
//                               ^ def c-kind
export namespace P {
  export namespace Q.Map { export const y = 1; }
  // Only Q is declared in P.
  export const map = new Map();
  //                     ^ outside
}
