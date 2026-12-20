// entry: go.def.package-clause
//
// The name in a package clause names nothing, also when the file imports a
// package of that name.
package log
//      ^ nothing

import "log"

func Print(s string) { log.Print(s) }
