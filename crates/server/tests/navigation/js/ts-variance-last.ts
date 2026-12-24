// entry: ts.def.type-level-declarations
type Env<S> = S;
export interface Variance<out Output, out Env> { output: Output }
//                                        ^ def env
//                                        ^ jump env
