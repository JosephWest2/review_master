// entry: js.def.parameters-catch-patterns
// From @types/chrome: a signature's parameter is not the namespace of its name.
declare namespace windows {
//                ^ def windows
  interface Window { id: 1 }
  function getAll(callback: (windows: Window[]) => void): void;
  //                         ^ def callback-windows
  //                         ^ jump callback-windows
  function isOpen(windows: unknown): windows is Window;
  //              ^ def tested
  //                                 ^ jump tested
  function same(windows: Window, other: typeof windows): void;
  //            ^ def same
  //                                           ^ jump same
  type All = (...windows: Window[]) => void;
  //             ^ def rest
  //             ^ jump rest
  interface Box { set(windows?: Window): void; new (windows: Window): Box; (windows: Window): 1 }
  //                  ^ def set
  //                  ^ jump set
  //                                                ^ def made
  //                                                ^ jump made
  //                                                                        ^ def called
  //                                                                        ^ jump called
  type Pair = [windows: Window, other: Window];
  //           ^ def label
  //           ^ jump label
  let after: typeof windows;
  //                ^ jump windows
}
abstract class Shape {}
declare function draw(Shape: number): void;
//                    ^ def shape-parameter
//                    ^ jump shape-parameter
// From @types/leaflet: a type's first name is never the parameter.
declare namespace geo { interface Point { x: 1 } }
//                ^ def geo
//                                ^ def point
declare function plot(geo: geo.Point): geo.Point;
//                         ^ list geo, geo-again
//                             ^ jump point
//                                     ^ list geo, geo-again
export function plotAll(geo: geo.Point) { return geo; }
//                      ^ def geo-parameter
//                           ^ list geo, geo-again
//                                               ^ jump geo-parameter
// From @types/kendo-ui: nor is the function's own name.
declare function culture(culture: string): void;
//               ^ def culture
//               ^ jump culture
// From Effect's migrators: a property that a signature takes apart.
interface Options { loader: 1; geo: 2 }
//                  ^ def loader
//                             ^ def geo-property
declare const run: ({ loader, geo }: Options) => void;
//                    ^ list loader
//                            ^ list geo-property
// The same names around casts, type arguments and longer paths.
declare namespace geo.shapes.flat { interface Square { x: 1 } }
//                ^ def geo-again
declare function wide(geo: geo.shapes.flat.Square): void;
//                         ^ list geo, geo-again
function cast(geo: unknown) { return [geo as geo.Point, make<geo.Point>]; }
//                                           ^ list geo, geo-again
//                                                           ^ list geo, geo-again
declare function make<T>(): T;
// A parameter of a method is no candidate for a member elsewhere.
interface Store { open(uniqueName: string): void }
declare const store: any;
store.uniqueName;
//    ^ nothing
