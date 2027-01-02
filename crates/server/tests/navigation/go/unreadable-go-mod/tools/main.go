// entry: go.imp.module-path-from-root-go-mod
package main

import "ex.org/r/lib"

func main() { lib.Find() }
//                ^ jump find; marked without go.mod
