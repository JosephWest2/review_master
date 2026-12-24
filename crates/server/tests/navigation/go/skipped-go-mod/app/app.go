// entry: go.imp.module-replace-directory
package app

import (
    "ex.org/c/lib"
    "ex.org/queue"
    "ex.org/r"
    "ex.org/s"
)

func run() {
    lib.Find()
    //  ^ jump root-find; clear without e2e/go.mod
    r.Find()
    //^ jump r-find; marked without go.work
    s.Find()
    //^ jump s-find; marked without s/go.mod
    queue.Find()
    //    ^ list q-find; marked without q/go.mod
}
