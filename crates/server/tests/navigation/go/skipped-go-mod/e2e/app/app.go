// entry: go.imp.module-replace-directory
package app

import (
    "ex.org/c/lib"
    "ex.org/r"
)

func run() {
    lib.Find()
    //  ^ jump e2e-find; marked without e2e/go.mod
    // The go.work does not use this module, so it changes nothing here.
    r.Find()
    //^ list r-find
}
