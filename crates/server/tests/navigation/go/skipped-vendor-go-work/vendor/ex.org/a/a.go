// entry: go.imp.vendored
package a

import "ex.org/b"

func Find() { b.Find() }
//   ^ def a-find
//              ^ jump b-find
