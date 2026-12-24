// entry: go.imp.module-replace-vendored
package a

import (
    "ex.org/d"
    "ex.org/late"
    "ex.org/r/lib"
)

func run() {
    d.Find()
    //^ list vendored, here
    // Not vendored yet: Go does not build it.
    late.Find()
    //   ^ list late-find
    lib.Find()
    //  ^ jump lib-find
}
