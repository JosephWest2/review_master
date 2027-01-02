// entry: go.imp.module-replace-directory
package main

import "ex.org/d"

// The vendor directory of another module says nothing about this one.
func main() { d.Find() }
//              ^ jump here
