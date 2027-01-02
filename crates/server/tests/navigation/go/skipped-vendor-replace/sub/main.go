// entry: go.imp.module-replace-vendored
package main

import "ex.org/d-go"

func main() { dgo.Find() }
//                ^ list sub-vendored, sub-here
