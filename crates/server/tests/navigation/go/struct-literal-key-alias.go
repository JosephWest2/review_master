// entry: go.def.struct-literal-key-alias
//
// A key in an alias's literal names the field of the struct it stands for:
// a struct type, an anonymous struct, another alias or a generic
// instantiation, also for an alias declared in a function. Controls: a defined type over the same struct, and an alias
// of a map type, whose key is a value.
package app

type terminalState struct{ mode int }
//                         ^ def mode-field

type State terminalState

type Alias = terminalState

type AliasOfAlias = Alias

type Counts map[int]int

type CountsAlias = Counts

func states(mode int) (State, Alias, AliasOfAlias, CountsAlias) {
    //      ^ def mode-param
    return State{mode: mode}, Alias{mode: mode}, AliasOfAlias{mode: mode}, CountsAlias{mode: mode}
    //           ^ jump mode-field
    //                              ^ jump mode-field
    //                                                        ^ jump mode-field
    //                                                                                 ^ jump mode-param
}

type Options = struct{ filter int }
//                     ^ def options-filter

type Box[T any] struct{ val T }
//                      ^ def box-val

type IntBox = Box[int]

func options(filter, val int) (Options, IntBox) {
    return Options{filter: filter}, IntBox{val: val}
    //             ^ jump options-filter
    //                                     ^ jump box-val
}

func local(rows []string) {
    type row = terminalState
    for _, mode := range rows {
        _ = row{mode: len(mode)}
        //      ^ jump mode-field
    }
}
