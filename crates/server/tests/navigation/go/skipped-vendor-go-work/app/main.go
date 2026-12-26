// entry: go.imp.vendored
package main

import (
    "ex.org/a"
    "ex.org/c"
    "ex.org/lib"
)

func main() {
    a.Find()
    //^ jump a-find
    // A module the workspace uses is built from its own directory.
    lib.Find()
    //  ^ jump lib-find
    // In a workspace, Go does not read the vendor directory of one module.
    c.Find()
    //^ outside
}
