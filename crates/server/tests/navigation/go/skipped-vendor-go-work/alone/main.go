// entry: go.imp.vendored
package main

import "ex.org/b"

// Written by `go work vendor`, and no go.work uses this module.
func main() { b.Find() }
//              ^ outside
