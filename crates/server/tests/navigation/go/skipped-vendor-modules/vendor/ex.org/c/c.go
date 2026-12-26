// entry: go.imp.vendored
package c

import "ex.org/a"

// The go.mod that came with the copy says nothing.
func run() { a.Find() }
//             ^ jump a-find
