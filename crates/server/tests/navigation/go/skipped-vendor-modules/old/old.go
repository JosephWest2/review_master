// entry: go.imp.vendored
package main

import "ex.org/a"

// Before go 1.14 in the go.mod, vendor is used only when asked for.
func main() { a.Find() }
//              ^ outside
