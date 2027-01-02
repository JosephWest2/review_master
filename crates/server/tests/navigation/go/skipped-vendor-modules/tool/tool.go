// entry: go.imp.vendored
package main

import "ex.org/a"

// The vendor directory of another module says nothing about this one.
func main() { a.Find() }
//              ^ outside
