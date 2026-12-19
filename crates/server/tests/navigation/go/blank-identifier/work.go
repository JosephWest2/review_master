// entry: go.def.blank-identifier
//
// `_` declares nothing, so no `_` leads anywhere: not to an earlier `_` and
// not to itself. Names beside it keep their answers.
package work

import "strconv"

const (
    _ = iota
//  ^ nothing
    first
//  ^ def first
)

var _ = first
//  ^ nothing
//      ^ jump first

func ids(words []string) (int, error) {
    id, _, err := split(words)
//  ^ def id
//      ^ nothing
//         ^ def err
    id, _, _ = split(words)
//  ^ jump id
//      ^ nothing
//         ^ nothing
    for _, w := range words {
//      ^ nothing
//         ^ def w
        _, err = strconv.Atoi(w)
//      ^ nothing
//         ^ jump err
    }
    return id, err
}

func split(words []string) (int, string, error) {
    return len(words), "", nil
}
