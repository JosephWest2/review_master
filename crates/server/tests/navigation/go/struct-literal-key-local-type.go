// entry: go.def.struct-literal-key-local-type
//
// The key of a map, slice or array type declared inside a function is a
// value. An element literal's key is the element struct's field.
package app

func local(key int) {
    //     ^ def key-param
    type byKey map[int]struct{ key int }
    //                         ^ def bykey-field
    _ = byKey{key: {key: 1}}
    //        ^ jump key-param
    //              ^ jump bykey-field
}

func slice(key int) {
    //     ^ def slice-param
    type rows []struct{ key int }
    _ = rows{key: {}}
    //       ^ jump slice-param
}

func array(key int) {
    //     ^ def array-param
    type grid [2]struct{ key int }
    _ = grid{key: {}}
    //       ^ jump array-param
}
