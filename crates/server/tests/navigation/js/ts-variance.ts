// entry: ts.def.type-level-declarations
interface Box<out T> { value: T }
//            ^ nothing
//                ^ def t
//                            ^ jump t
interface Sink<in U> { set(x: U): void }
//             ^ nothing
//                ^ def u
//                            ^ jump u
interface Both<in out V> { data: V }
//                ^ nothing
//                    ^ def v
//                               ^ jump v
class Literal<const W> { value!: W }
//                  ^ def w
//                               ^ jump w
interface Bound<out S extends string> { value: S }
//                  ^ def s
//                                             ^ jump s
