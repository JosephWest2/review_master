// entry: go.def.package-var-before-declaration
//
// Error recovery can leave a function's `:=` at file level, as Go 1.26's
// `new("…")` does in kubernetes' serviceaccount token test and fiber's
// transport test, reduced here to a stray key and brace. That is no package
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
