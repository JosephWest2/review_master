// entry: go.def.package-var-before-declaration
//
// Error recovery can leave a function's `:=` at file level, as Go 1.26's
// `new("…")` does in kubernetes' serviceaccount token test, reduced here to
// a stray key and brace. That is no package variable visible above it.
package decl

    want: true,
}

func (g *getter) Get(ctx int) {
    //               ^ jump get-ctx; known failure: gets list file-ctx
    //               ^ def get-ctx
    ctx := 1
//  ^ def file-ctx
