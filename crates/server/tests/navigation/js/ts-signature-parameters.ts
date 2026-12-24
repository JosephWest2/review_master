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
//                         ^ jump geo
//                             ^ jump point
//                                     ^ jump geo
export function plotAll(geo: geo.Point) { return geo; }
//                      ^ def geo-parameter
//                           ^ jump geo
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
