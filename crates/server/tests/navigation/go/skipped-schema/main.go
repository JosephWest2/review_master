// entry: all.def.skipped-file-marks-side-incomplete
package main
import "lib"
const Bonus = 1
//    ^ def bonus
var v = lib.Scores{Bonus: 42}
//                 ^ jump bonus
var w = lib.Public{Value: 1}
//                 ^ jump field
