// entry: js.def.parameters-catch-patterns
// Reduced from Effect's Array.ts: without semicolons the first signature holds
// the next one, whose parameters are not uses of the first's.
export const cartesian: {
  <B>(that: ReadonlyArray<B>): <A>(self: ReadonlyArray<A>) => Array<[A, B]>
  <A, B>(self: ReadonlyArray<A>, that: ReadonlyArray<B>): Array<[A, B]>
  //     ^ nothing
  //                             ^ nothing
} = dual(
)
