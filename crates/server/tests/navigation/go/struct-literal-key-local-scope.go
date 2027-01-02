// entry: go.def.struct-literal-key-alias
//
// Without a parse error, a key follows only a local type in scope. Here `R`
// in `two` comes from the dot import, not from `one`'s alias.
package app

import . "example.org/maps"

type base struct{ name int }

func one() {
    type R = base
    _ = R{name: 1}
}

func two() {
    name := 2
    // ^ def two-name
    _ = R{name: name}
    //    ^ jump two-name
}
