// entry: go.def.type-switch-and-select-bindings
//
// `switch v := v.(type)` declares a new v in each case clause. In a case
// body, v is that new variable. The v after `:=` is still the parameter.
// `case v := <-ch` in a select declares v for that case only.
package shapes

import (
    "net/url"
    "reflect"
)

func describe(v any) int {
    //        ^ def param
    switch v := v.(type) {
    //     ^ def case
    //     ^ jump case
    //          ^ jump param
    case int:
        return v
        //     ^ jump case
    case string:
        return len(v)
        //         ^ jump case
    }
    return len(v.(string))
    //         ^ jump param
}

// A new name for the case variable is declared the same way.
func measure(value any) int {
    //       ^ def value
    switch n := value.(type) {
    //     ^ def n
    //          ^ jump value
    case int:
        return n
        //     ^ jump n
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

func receive(v int, ch chan int, done chan bool) int {
    //       ^ def outer
    select {
    case v := <-ch:
    //   ^ def received
    //   ^ jump received
        return v
        //     ^ jump received
    case ok := <-done:
    //   ^ def ok
        if ok {
        // ^ jump ok
            return v
            //     ^ jump outer
        }
    }
    return v
    //     ^ jump outer
}

// A later case's type list does not see the case variable.
func address(x any) string {
    switch url := x.(type) {
    //     ^ def url-case
    case string:
        return url
        //     ^ jump url-case
    case *url.URL:
    //    ^ jump type-switch-binding.go:9
        return url.Host
        //     ^ jump url-case
    }
    return ""
}

// The shape of scanOne in Go's fmt/scan.go: a case body declares v again.
func scan(arg any, ptr reflect.Value) {
    switch v := arg.(type) {
    case *bool:
        *v = true
    default:
        switch v := ptr.Elem(); v.Kind() {
        //     ^ def inner
        //                      ^ jump inner
        case reflect.Bool:
            v.SetBool(true)
        //  ^ jump inner
        }
    }
}
