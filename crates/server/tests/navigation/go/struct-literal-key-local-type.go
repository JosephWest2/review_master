// entry: go.def.struct-literal-key-local-type
//
// The key of a map type declared inside a function is a value, but the index
// sees only the element struct's fields of that name.
package app

func local(key int) {
    //     ^ def key-param
    type byKey map[int]struct{ key int }
    //                         ^ def bykey-field
    _ = byKey{key: {key: 1}}
    //        ^ jump key-param; known failure: gets jump bykey-field
    //              ^ jump bykey-field
}
