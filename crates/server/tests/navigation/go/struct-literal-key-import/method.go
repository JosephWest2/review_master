// entry: go.def.struct-literal-key
//
// A key of a struct from another package names its own field or embedded
// type, not a field of a struct written in one of its methods.
package app

import user_model "example.org/app/user"

func request(m user_model.Meta) {
    _ = user_model.Request{Name: "x", Meta: m}
    //                     ^ jump request-name
    //                                ^ jump meta-type
}
