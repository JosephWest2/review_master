// entry: go.def.struct-literal-key
//
// A type declared as a struct under one build tag and over another type under
// another: the key names the struct's field, whichever file comes first.
package app

func use(name, width int) {
//       ^ def name-param
    _ = Opts{name: name}
    //       ^ jump opts-name
    _ = Late{name: name}
    //       ^ jump late-name
    _ = Pair{width: width}
    //       ^ jump pair-width
    _ = Tall{width: width}
    //       ^ jump tall-width
}
