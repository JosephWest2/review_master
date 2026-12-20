// entry: go.def.struct-literal-key
//
// A key in the element literal of a named slice type names a field of its
// element struct, written in place or declared as a type.
package app

type Rows []struct{ name string }
//                  ^ def rows-field

func rows(name string) Rows {
    //    ^ def rows-param
    return Rows{{name: name}}
    //           ^ jump rows-field
    //                 ^ jump rows-param
}

type Item struct{ id int }
//                ^ def item-field

type Items []*Item

func items(id int) Items {
    //     ^ def items-param
    return Items{{id: id}}
    //            ^ jump item-field
    //                ^ jump items-param
}
