// entry: ts.mem.namespace-members
declare namespace Shop {
  interface Payout { original: Shop.Payout; kind: Shop.Payout.Kind }
  //        ^ def payout
  //                                ^ jump payout
  namespace Payout { type Kind = "a" }
}
// A type parameter of the merged interface is no member of the namespace.
export declare namespace S { type Fields = {}; type K<F extends S.Fields> = F }
//                                ^ def fields
//                                                                ^ jump fields
export interface S<Fields extends S.Fields> { f: Fields }
//                                  ^ jump fields
