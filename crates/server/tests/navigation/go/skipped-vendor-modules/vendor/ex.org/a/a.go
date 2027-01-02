// entry: go.imp.vendored
package a

import "gopkg.in/b.v2"

func Find() { bee.Find() }
//   ^ def a-find
//                ^ jump b-find
