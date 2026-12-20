// entry: go.def.struct-literal-key-other-types
//
// A key in the element literal of a named slice type is a struct field, but
// the struct is not found through the named type, so the key is read as a
// plain name and jumps to the parameter of the same name.
package app

type Rows []struct{ name string }
//                  ^ def rows-field

func rows(name string) Rows {
    //    ^ def rows-param
    return Rows{{name: name}}
    //           ^ jump rows-field; known failure: gets jump rows-param
    //                 ^ jump rows-param
}
