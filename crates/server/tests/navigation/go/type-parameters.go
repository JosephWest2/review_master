// entry: go.def.type-parameters
//
// `[T any]` declares a type parameter. Inside the generic function, T is that
// parameter, even when the package also declares a type named T.
package numbers

type T int
//   ^ def package-type

func Max[T any](a, b T) T {
//       ^ def type-param
//                   ^ jump type-param
//                      ^ jump type-param
    return a
}

// A generic type's parameter, and a constraint naming another parameter.
type Box[T any, S ~[]T] struct{ items S }
//       ^ def box-param
//              ^ def box-slice
//                   ^ jump box-param
//                                    ^ jump box-slice

// The receiver declares the method's own parameters, under any name.
func (b *Box[U, _]) First() U { return b.items[0] }
//           ^ def receiver-param
//                          ^ jump receiver-param
func (b Box[T, S]) Last(other Box[T, S]) T { return b.items[len(b.items)-1] }
//          ^ def receiver-t
//                                ^ jump receiver-t
//                                       ^ jump receiver-t

// The declaration's own name is not a use of a parameter of that name (lo).
func Slice[T any, Slice ~[]T](items Slice) Slice { return items }
//   ^ def slice-func
//   ^ jump slice-func
//                ^ def slice-param
//                                  ^ jump slice-param

// Control: outside the generic function, T is the package type.
func Double(x T) T {
//            ^ jump package-type
    return x * 2
}
