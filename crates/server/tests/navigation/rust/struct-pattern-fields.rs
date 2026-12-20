// entry: rust.mem.struct-pattern-fields
struct Widget { x: i32, y: i32 }
//              ^ def fx
//                      ^ def fy
enum Shape { Dot { x: i32, y: i32 } }
//                 ^ def dx
//                         ^ def dy
fn split(w: Widget, s: Shape, x: i32, y: i32) -> i32 {
//                            ^ def px
//                                    ^ def py
    let Widget { x: a, y } = w;
//               ^ list fx, dx
//                  ^ def a
//                     ^ def sy
//                     ^ jump sy
    let b = match s {
        Shape::Dot { x: x, y: ref yy } => x + yy,
//                   ^ list fx, dx
//                      ^ def bx
//                         ^ list fy, dy
//                                        ^ jump bx
    };
    a + y + b + x
//      ^ jump sy
//              ^ jump px
}
