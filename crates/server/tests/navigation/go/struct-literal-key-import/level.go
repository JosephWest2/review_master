// entry: go.def.struct-literal-key
//
// A key matches a field only at the level of the struct that owns it: the
// key of a map, or the index of a slice, whose elements are structs is a
// value. A promoted field can share its name with a type, so its key gets
// the list.
package app

import user_model "example.org/app/user"

const Idx = 0
//    ^ def idx-const

func level(k string) {
//         ^ def k-param
    _ = user_model.Table{k: {Name: 1}}
    //                   ^ jump k-param
    //                       ^ jump table-name
    _ = user_model.List{Idx: {Idx: "a"}}
    //                  ^ jump idx-const
    //                        ^ jump list-idx
    _ = user_model.Params{Range: user_model.Range{}}
    //                    ^ list position-range, range-type
}
