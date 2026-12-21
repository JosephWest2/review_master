// entry: go.def.recovered-short-var
//
// Error recovery can leave a function's `:=` at file level, as Go 1.26's
// `new("…")` did in kubernetes' serviceaccount token test and fiber's
// transport test before the grammar read it, reduced here to a stray key and
// brace. That is no package
// variable, and where it ends is unknown, so a use below gets a list.
package decl

    want: true,
}

func (g *getter) Get(ctx int) {
    //               ^ jump get-ctx; known failure: gets nothing
    //               ^ def get-ctx
    ctx := 1
//  ^ def file-ctx

func later() int {
    return ctx
    //     ^ list file-ctx
}
