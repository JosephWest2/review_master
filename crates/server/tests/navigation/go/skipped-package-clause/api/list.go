// entry: all.def.skipped-file-marks-side-incomplete
package api

type List map[string]int

type Twin map[string]int
//   ^ def twin

type Pair struct {
//   ^ def pair
    Left []int
//  ^ def left
}

type Wrap struct {
    Pair
    Twin
}

// more.go declares a type of the name, and mentions the others.
func use(a string, n uint8) {
    //      ^ outside
    //               ^ nothing
}
