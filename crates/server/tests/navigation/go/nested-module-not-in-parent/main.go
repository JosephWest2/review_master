// entry: go.imp.module-copy-in-repository
package main

import (
    "ex.org/p/lib"
    "ex.org/p/tools/gen"
)

func main() {
    // tools/ has a go.mod of its own, so the parent module does not hold
    // it: the go command needs a required ex.org/p/tools.
    gen.Run()
    //  ^ list gen-run
    lib.Find()
    //  ^ jump find
}
