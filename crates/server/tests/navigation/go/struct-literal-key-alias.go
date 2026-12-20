// entry: go.def.struct-literal-key-alias
//
// An alias is not a declaration yet (#330), so a key in its literal is
// read as a plain name. Controls: a defined type over the same struct, and
// an alias of a map type, whose key is a value.
package app

type terminalState struct{ mode int }
//                         ^ def mode-field

type State terminalState

type Alias = terminalState

type Counts map[int]int

type CountsAlias = Counts

func states(mode int) (State, Alias, CountsAlias) {
    //      ^ def mode-param
    return State{mode: mode}, Alias{mode: mode}, CountsAlias{mode: mode}
    //           ^ jump mode-field
    //                              ^ jump mode-field; known failure: gets jump mode-param
    //                                                       ^ jump mode-param
}
