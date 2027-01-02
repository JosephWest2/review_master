// entry: ts.mem.namespace-members
// Reduced from Effect's Schema.ts: the root of this file is an error node.
export declare namespace TupleWithRest {
  type MakeIn<M extends ReadonlyArray<unknown>, Rest extends TupleWithRest.Rest> = Rest extends
  //   ^ def make-in
    readonly [infer Head extends Constraint, ...infer Tail extends ReadonlyArray<Constraint>] ? readonly [
    ] :
    M
}
export interface TupleWithRest<
  readonly "Encoded": TupleWithRest.Encoded<S["Encoded"], Rest>
  readonly "~type.make": TupleWithRest.MakeIn<S["~type.make"], Rest>
  //                                   ^ jump make-in; known failure: gets list make-in
export function toFormatter<S extends Constraint>(schema: S, options?: {
  readonly onBefore?:
