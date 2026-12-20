// entry: go.def.declaration-name-vs-variable
//
// A function's own name is its declaration, even when a parameter or named
// result has the same name (`func tag(tag string)` in the Go standard
// library, `func versions(...) (versions []string, ...)`).
package p

func tag(tag string) string {
//   ^ def fn
//   ^ jump fn
//       ^ def param
    return tag
    //     ^ jump param
}

func versions() (versions []string) {
//   ^ def versions
//   ^ jump versions
//               ^ def result
    return versions
    //     ^ jump result
}

func use() { tag("x"); versions() }
//           ^ jump fn
//                     ^ jump versions
