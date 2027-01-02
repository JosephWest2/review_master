// entry: go.imp.module-replace-directory
package main

import (
    "ex.org/r/gone"
    "ex.org/r/lib"
    "ex.org/r/sub"
)

func main() {
    lib.Find()
    //  ^ jump lib-find
    // Only the parent module is replaced: Go downloads the required one.
    sub.Find()
    //  ^ list sub-find
    // No module here has the package.
    gone.Find()
    //   ^ outside
}
