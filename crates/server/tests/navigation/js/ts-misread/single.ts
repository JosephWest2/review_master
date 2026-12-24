// entry: ts.def.type-level-declarations
// Reduced from Effect's Array.ts.
  <Left, B>(self: ReadonlyArray<Left>, that: ReadonlyArray<B>): Array<[Left, B]>
  // ^ def left
  // ^ jump left
  //                            ^ jump left
