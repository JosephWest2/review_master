// entry: go.def.package-var-before-declaration
//
// A package variable or constant is visible in the whole package, also above
// its declaration in the same file and inside a grouped block.
package app

func sizes() (int, int, int) { return limit + width, height, depth }
//                                    ^ jump limit
//                                            ^ jump width
//                                                   ^ jump height
//                                                           ^ jump depth

var (
    width  = 2
    // ^ def width
    height = 4
    // ^ def height
)

const depth = 8
//    ^ def depth

// A type parameter hides a package variable declared further down.
func pick[V any]() V { return *(*V)(nil) }
//        ^ def type-v
//                               ^ jump type-v; known failure: gets jump var-v

var V = 1
//  ^ def var-v
