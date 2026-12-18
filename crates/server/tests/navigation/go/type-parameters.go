// entry: go.def.type-parameters
//
// `[T any]` declares a type parameter. Inside the generic function, T is that
// parameter, even when the package also declares a type named T.
package numbers

type T int
//   ^ def package-type

func Max[T any](a, b T) T {
//       ^ def type-param
//                   ^ jump type-param; known failure: gets jump package-type
    return a
}

// Control: outside the generic function, T is the package type.
func Double(x T) T {
//            ^ jump package-type
    return x * 2
}
