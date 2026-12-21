// entry: go.def.struct-literal-key
//
// A key in a named type's literal is that type's field, even with an
// anonymous struct's field of the same name in the same function.
package app

type Inner struct{ name string }
//                 ^ def inner-name

func inner() {
    tests := []struct{ name string }{{name: "x"}}
    //                 ^ def inner-table
    //                                ^ jump inner-table
    _ = Inner{name: "y"}
    //        ^ jump inner-name
    _ = []*Inner{{name: "w"}}
    //            ^ jump inner-name
    _ = tests
}
