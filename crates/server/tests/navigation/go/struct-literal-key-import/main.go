// entry: go.def.struct-literal-key
//
// A key in the literal of a struct from another package of the repository
// names its field. Control: the key of a map type from there is a value.
package app

import user_model "example.org/app/user"

func Name() string { return "" }
//   ^ def name-func

func build(key, value string) {
    //     ^ def key
    _ = &user_model.User{Name: Name()}
    //                   ^ jump user-name
    //                         ^ jump name-func
    _ = user_model.Labels{key: value}
    //                    ^ jump key
}

// An alias of a struct from another package.
type Person = user_model.User

var attr = Attr{Size: 1}
//              ^ list stub-size, user-size

var person = Person{Name: Name()}
//                  ^ jump user-name
