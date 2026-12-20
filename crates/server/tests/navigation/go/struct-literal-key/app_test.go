// entry: go.def.struct-literal-key
//
// A test table's anonymous struct: the key is the field declared above it,
// and a key in another file never jumps to it.
package app

func table() {
    addr := "x"
    // ^ def table-local
    tests := []struct {
        addr string
        // ^ def table-field
    }{
        {addr: addr},
        //^ jump table-field
        //     ^ jump table-local; known failure: gets list table-local, table-field
    }
    _ = tests
}

func cases() {
    cases := []struct{ name string }{{name: "z"}}
    _ = cases
}
