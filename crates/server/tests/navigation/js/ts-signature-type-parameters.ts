// entry: ts.def.type-level-declarations
export interface O {
  <A, E2 = never>(a: A): E2
  //  ^ def first
  //  ^ jump first
  <B, E2 = never>(b: B): E2
  //  ^ jump second; known failure: gets list first
  //  ^ def second
}
