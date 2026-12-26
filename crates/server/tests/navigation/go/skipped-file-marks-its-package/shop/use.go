// entry: all.def.skipped-file-marks-side-incomplete
//
// A Go name is declared only for its package. The index skips
// shop/skipped.go and other/skipped.go (their last lines are too long).
// shop/skipped.go declares Sum too, as under another build tag, so a use of
// Sum in package shop is a list. It only uses Total, which still jumps.
// other/skipped.go spells Count, but it is another package, so Count still
// jumps.
package shop

func use() int {
    return Count() + Total() + Sum()
    //     ^ jump count
    //               ^ jump total
    //                         ^ list sum
}
