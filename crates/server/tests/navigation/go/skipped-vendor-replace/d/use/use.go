// entry: go.imp.module-path-from-root-go-mod
package use

import "ex.org/d"

// This file is in d's own module.
func run() { d.Find() }
//             ^ jump here
