// entry: ts.mem.namespace-members
enum Color { Red, Green }
//   ^ def color
//           ^ def red
//                ^ def green
function paint() { const Color = { Red: "r" }; return Color.Red; }
//                                                          ^ nothing
function param(Color: { Green: number }) { return Color.Green; }
//                      ^ def param-green
//                                                      ^ list param-green
for (const Color of colors) { Color.Red; }
//                                  ^ nothing
function destructured({ Color }) { return Color.Red; }
//                                              ^ nothing
try {} catch (Color) { Color.Red; }
//                           ^ nothing
const arrow = Color => Color.Red;
//                           ^ nothing
function later() { let Color; Color = { Red: 1 }; return Color.Red; }
//                                                             ^ nothing
function hoist() { return Color.Red; var Color; }
//                              ^ nothing
namespace N { export const x = 1; export function f() {} }
//                         ^ def x
//                                                ^ def f
function local(x: number) { const N = { x }; return N.x; }
//                                                    ^ nothing
function h(N) { N.f(); }
//                ^ nothing
namespace Inside {
  export const flag = 1;
  //           ^ def flag
  export function read(Inside) { return Inside.flag; }
  //                                           ^ nothing
}
function sibling() {
  { enum Mode { Dark } }
  //            ^ def dark
  const Mode = { Dark: true };
  return Mode.Dark;
  //          ^ nothing
}
const defaulted = (Color = { Red: 1 }) => Color.Red;
//                                              ^ nothing
for (const Color of [{ Red: 1 }]) { Color.Red; }
//                                        ^ nothing
function unpack({ Color } = { Color: { Red: 1 } }) { return Color.Red; }
//                                                                ^ nothing
function typed(Color: unknown): Color.Red { return 0; }
//                              ^ jump color
//                                    ^ jump red
const value = Color.Red;
//                  ^ jump red
function other(palette: typeof Color) { return palette.Red; }
//                                                     ^ list red
