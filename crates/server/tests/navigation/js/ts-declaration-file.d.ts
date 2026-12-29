// entry: ts.mem.namespace-members
// Without declare, a namespace of a declaration file still exports its members.
export namespace Lin { interface G { x: string } interface E { g: Lin.G } }
//                               ^ def g
//                                                                    ^ jump g
// A property of the merged class is not the namespace's member. From stripe.
export class Stripe { errors: typeof Stripe.errors; }
//                    ^ def errors
//                                          ^ list errors
export namespace Stripe { export type Kind = 1; }
