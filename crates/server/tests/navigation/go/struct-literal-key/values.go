// entry: go.def.struct-literal-key
//
// Control: the keys of a map, slice or array literal are values, also when
// the map type is named or the element literal leaves its type out.
package app

const keyA = "a"
//    ^ def key-a

const idx = 1
//    ^ def idx

type Results map[string]int

var named = Results{keyA: 1}
//                  ^ jump key-a

var nested = map[string]map[string]int{"r": {keyA: 1}}
//                                           ^ jump key-a

var array = [...]string{idx: "x"}
//                      ^ jump idx

var rows = [][]string{{idx: "x"}}
//                     ^ jump idx

type Seen map[any]bool

var seen = Seen{nil: true}
//              ^ outside
