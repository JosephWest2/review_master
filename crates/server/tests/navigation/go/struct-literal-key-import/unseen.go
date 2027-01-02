// entry: go.def.struct-literal-key-unseen-type
//
// A field of another package's type is exported, so in the literal of a type
// the index does not see a capitalised key is a field: it gets every field
// and type of that name, never a local or package name. A lower-case key is
// read as a value, as in a map.
package app

import (
    "net/http"

    "example.org/tools"
)

var Addr = ":80"
//  ^ def addr-var

func serve(name string) {
    //     ^ def name-param
    _ = http.Header{name: nil}
    //              ^ jump name-param
    _ = tools.Tool{Name: Name()}
    //             ^ list user-name, tool-name
    _ = http.Server{Addr: Addr}
    //              ^ outside; known failure: gets nothing
    //                    ^ jump addr-var
}
