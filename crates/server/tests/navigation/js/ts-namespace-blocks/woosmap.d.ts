// entry: ts.mem.namespace-members
// From @types/woosmap.map: the inner block ends right before the outer one.
declare namespace woosmap.map.marker {
  interface PinOptions {
    map?: number;
  }
}
declare namespace woosmap.map {
  class Marker { a: 1 }
  //    ^ def marker
  interface Event { marker: woosmap.map.Marker }
  //                                    ^ jump marker
}
