// entry: ts.mem.namespace-members
// Without declare, a namespace of a declaration file still exports its members.
export namespace Lin { interface G { x: string } interface E { g: Lin.G } }
//                               ^ def g
//                                                                    ^ jump g
