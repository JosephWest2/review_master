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

type local map[string]struct{ key int }
//                            ^ def local-key

type over local

func overs(key string) over {
//         ^ def over-param
    return over{key: {key: 1}}
    //          ^ jump over-param
    //                ^ jump local-key
}

type Cell struct{ v int }
//                ^ def cell-field

type Grid [][]Cell

func grid(v int) Grid {
//        ^ def grid-param
    return Grid{{{v: v}}}
    //            ^ jump cell-field
    //               ^ jump grid-param
}

const idx = 0
//    ^ def idx-const

type Entry struct{ idx int }
//                 ^ def entry-idx

type Indexed []Entry

func indexed() Indexed {
    return Indexed{idx: {idx: 1}}
    //             ^ jump idx-const
    //                   ^ jump entry-idx
}
