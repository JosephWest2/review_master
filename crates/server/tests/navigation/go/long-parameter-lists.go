// entry: go.def.long-parameter-lists
//
// tree-sitter-go reads the first names of a list of ten or more as unnamed
// parameters of a type (`reflect/abi_test.go` in the Go standard library).
// Every name is a parameter.
package p

type a int
//   ^ def type-a
type E struct{}
//   ^ def type-e

func params(a, b, c, d, e, f, g, h, i, j int) int {
//          ^ def param-a
//          ^ jump param-a
    return a + j
//         ^ jump param-a
}

func results() (a, b, c, d, e, f, g, h, i, j int) {
//              ^ def result-a
    a = 1
//  ^ jump result-a
    return
}

func after(x int, a, b, c, d, e, f, g, h, i, j int) int {
//         ^ def after-x
//                ^ def after-a
    return x + a
//         ^ jump after-x
//             ^ jump after-a
}

var callback = func(a, b, c, d, e, f, g, h, i, j int) int { return a }
//                  ^ def literal-a
//                                                                 ^ jump literal-a

// A function type's names are left as they were, so a later use still means
// the outer declaration.
var x = 1
//  ^ def outer-x

func typeLocal() int {
    var cb func(x, b, c, d, e, f, g, h, i, j int)
    _ = cb
    return x
//         ^ jump outer-x
}

func typeParam(cb func(x, b, c, d, e, f, g, h, i, j int)) int { return x }
//                                                                     ^ jump outer-x

func typeElement() int {
    m := map[string]func(x, b, c, d, e, f, g, h, i, j int){}
    _ = m
    return x
//         ^ jump outer-x
}

// Control: a list of types alone stays a list of types, and a receiver's
// type stays a type.
func unnamed(a, a, a, a, a, a, a, a, a, a, a) {}
//           ^ jump type-a
func (e E) method(a, b, c, d, e2, f, g, h, i, j int) {}
//      ^ jump type-e
