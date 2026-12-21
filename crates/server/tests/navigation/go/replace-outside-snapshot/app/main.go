// entry: go.imp.outside-module
package main

import (
    "ex.org/fork"
    "ex.org/lib"
)

func main() {
    lib.Find()
    //  ^ outside
    fork.Find()
    //   ^ outside
}
