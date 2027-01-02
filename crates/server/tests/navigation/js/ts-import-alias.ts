// entry: ts.mem.namespace-members
// From typescript.d.ts and @types/react-data-grid: an alias can name a type, a
// value or a namespace.
declare namespace N {
  interface Filter { a: 1 }
  //        ^ def filter
  class Row { a: 1 }
  //    ^ def row
  type Kind = 1;
  //   ^ def kind
  const size: number;
  //    ^ def size
  namespace Inner { interface Deep { a: 1 } }
  //        ^ def inner
  //                          ^ def deep
  namespace Grid {
    import Filter = N.Filter;
    //                ^ jump filter
    import Row = N.Row;
    //             ^ jump row
    export import Kind = N.Kind;
    //                     ^ jump kind
    import size = N.size;
    //              ^ jump size
    import Inner = N.Inner;
    //               ^ jump inner
    import Deep = N.Inner.Deep;
    //              ^ jump inner
    //                    ^ jump deep
  }
}
// A property is no part of an alias, as in a type.
interface Merged { Part(): void }
declare namespace Merged { interface Part { a: 1 } }
//                                   ^ def part
import Part = Merged.Part;
//                   ^ jump part
// A name before the last is the namespace, not the interface merged with it.
declare namespace Outer { interface Both { a: 1 } namespace Both { type End = 1 } }
//                                                          ^ def both
//                                                                      ^ def end
import End = Outer.Both.End;
//                 ^ jump both
//                      ^ jump end
