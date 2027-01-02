// entry: go.card.predeclared-type-operands
//
// The grammar reads the operand of `new` and `make`, and the `T` of
// `F[T](x)`, as a value, since Go 1.26 lets `new` take one. A predeclared
// type there answers as it does in any other type position, never with the
// fields that share its name. A field named `bool` hides the card everywhere
// in its package (#335).
package app

type flags struct {
    bool bool
//  ^ def bool-field
}

func convert[T any](v any) T { return v.(T) }

func use(f flags) {
    var n int64
    //    ^ outside
    p := new(int64)
    //       ^ outside
    q := new(*float64)
    //         ^ outside
    r := convert[float64](n)
    //           ^ outside
    s := make(map[string]int)
    //                   ^ outside
    var ok bool
    //     ^ outside; known failure: gets nothing
    t := new(bool)
    //       ^ outside; known failure: gets nothing
    u := convert[bool](f.bool)
    //           ^ outside; known failure: gets nothing
    _, _, _, _, _, _, _ = p, q, r, s, ok, t, u
}
