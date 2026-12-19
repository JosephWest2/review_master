// entry: go.def.blank-identifier
//
// A blank import names no package, so a later `_` does not lead to it.
package link

import (
    "os"
    _ "unsafe"
)

func remove(path string) {
    _ = os.Remove(path)
//  ^ nothing
}
