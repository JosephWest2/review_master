// entry: go.def.type-parameters
//
// Go 1.27 lets a method declare type parameters of its own. The file parses
// cleanly: the method's parameter is a type in its signature and body, and
// the declarations after it keep their answers.
package app

type Box[T any] struct{ v T }

func (b Box[T]) Map[U any](f func(T) U) Box[U] {
    //              ^ def map-u
    var out U
    //      ^ jump map-u
    out = f(b.v)
    return Box[U]{v: out}
    //         ^ jump map-u
}

type Pair struct{ left, right int }
//   ^ def pair

func swap(p Pair) Pair {
    //      ^ jump pair
    return Pair{left: p.right, right: p.left}
    //     ^ jump pair
}
