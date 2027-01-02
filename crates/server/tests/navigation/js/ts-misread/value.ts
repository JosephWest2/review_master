// entry: ts.def.type-level-declarations
// Reduced from Effect's Stream.ts, where the first name is a misread use.
) => [Arg] extends [Stream<infer A, infer _E, infer R>] ? Stream<A, never, R>
//    ^ jump arg
export const ignoreCause: <
  Arg extends Stream<any, any, any> | {
//^ def arg
  } | undefined
>(
