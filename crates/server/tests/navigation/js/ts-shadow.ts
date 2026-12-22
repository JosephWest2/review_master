// entry: ts.mem.namespace-members
enum Color { Red, Green }
//           ^ def red
//                ^ def green
function paint() { const Color = { Red: "r" }; return Color.Red; }
//                                                          ^ list red
function param(Color: { Green: number }) { return Color.Green; }
//                      ^ def param-green
//                                                      ^ list param-green
for (const Color of colors) { Color.Red; }
//                                  ^ list red
function destructured({ Color }) { return Color.Red; }
//                                              ^ list red
try {} catch (Color) { Color.Red; }
//                           ^ list red
const arrow = Color => Color.Red;
//                           ^ list red
function later() { let Color; Color = { Red: 1 }; return Color.Red; }
//                                                             ^ list red
function hoist() { return Color.Red; var Color; }
//                              ^ list red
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
  //          ^ list dark
}
