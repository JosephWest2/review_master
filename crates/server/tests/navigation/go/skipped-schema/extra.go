// entry: all.def.skipped-file-marks-side-incomplete
package main
import s "lib"
import "outside"
const bonus = 1
//    ^ def value
var y = outside.Map{bonus: 1}
//                  ^ jump value; marked without lib/maps.go
var z = s.Scores{bonus: 1}
//               ^ jump value; marked without lib/also.go
