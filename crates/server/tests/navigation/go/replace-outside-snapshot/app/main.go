// entry: go.imp.outside-module
package main

import (
    "ex.org/fork"
    "ex.org/gen"
    "ex.org/lib"
)

func main() {
    lib.Find()
    //  ^ outside
    fork.Find()
    //   ^ outside
    // The directory has no Go files here, as when they are generated.
    gen.Find()
    //  ^ outside
}
