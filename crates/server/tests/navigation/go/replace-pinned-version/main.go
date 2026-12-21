// entry: go.imp.module-replace-directory
package main

import (
    "ex.org/any"
    "ex.org/dep"
    "ex.org/ind"
    "ex.org/other"
    "ex.org/same"
)

func main() {
    same.Find()
    //   ^ jump same-find
    other.Find()
    //    ^ outside
    any.Find()
    //  ^ jump any-find
    ind.Find()
    //  ^ jump ind-find
    dep.Find()
    //  ^ list dep-find
}
