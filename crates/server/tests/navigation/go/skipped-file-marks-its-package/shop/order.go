// entry: all.def.skipped-file-marks-side-incomplete
package shop

// Order is declared in skipped.go, so the index cannot tell a struct key from
// a map key here. It must not jump to the parameter.
func order(count int) *Order {
    //       ^ def param
    return &Order{count: count}
    //            ^ nothing
    //                   ^ jump param
}
