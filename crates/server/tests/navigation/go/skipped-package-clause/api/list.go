// entry: all.def.skipped-file-marks-side-incomplete
package api

type List map[string]int

type Twin map[string]int
//   ^ def twin

type Pair struct {
    Left []int
//  ^ def left
}

// more.go declares a type of the name, and mentions the others.
func use(a string, n uint8) {
    //      ^ outside
    //               ^ nothing
}
