// entry: go.imp.module-replace-directory
package app

import (
    "ex.org/c/lib"
    "ex.org/q"
    "ex.org/r"
)

func run() {
    lib.Find()
    //  ^ jump root-find; clear without e2e/go.mod
    r.Find()
    //^ jump r-find; marked without go.work
    q.Find()
    //^ list q-find; marked without q/go.mod
}
