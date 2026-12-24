// entry: all.def.skipped-file-marks-side-incomplete
//
// A Go name is declared only for its package. The index skips
// shop/skipped.go and other/skipped.go (their last lines are too long).
// shop/skipped.go spells Total, so a use of Total in package shop is a list.
// other/skipped.go spells Count, but it is another package, so Count still
// jumps.
package shop

func use() int {
    return Count() + Total()
    //     ^ jump count
    //               ^ list total
}
