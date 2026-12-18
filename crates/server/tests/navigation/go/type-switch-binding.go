// entry: go.def.type-switch-and-select-bindings
//
// `switch v := v.(type)` declares a new v in each case clause. In a case
// body, v is that new variable. The v after `:=` is still the parameter.
package shapes

func describe(v any) int {
    //        ^ def param
    switch v := v.(type) {
    //     ^ def case
    //          ^ jump param
    case int:
        return v
        //     ^ jump case; known failure: gets jump param
    }
    return 0
}

// With a new name for the case variable, the reader gets nothing.
func measure(value any) int {
    //       ^ def value
    switch n := value.(type) {
    //     ^ def n
    //          ^ jump value
    case int:
        return n
        //     ^ jump n; known failure: gets nothing
    }
    return 0
}

// Control: a type assertion outside a switch declares its variable.
func size(value any) int {
    number, _ := value.(int)
    //^ def asserted
    return number
    //     ^ jump asserted
}
