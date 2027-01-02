// entry: rust.def.struct-literal-values
struct Widget { x: i32, y: i32 }
//              ^ def fx
fn make(v: i32, name: i32, x: i32) -> Widget {
//      ^ def v
//              ^ def name
//                         ^ def px
    let a = Widget { x: v, y: name };
//                   ^ list fx
//                      ^ jump v
//                            ^ jump name
    let b = Widget { x: x + 0, y: a.y };
//                      ^ jump px
    Widget { x: x, y: b.y }
//           ^ list fx
//              ^ jump px
}
