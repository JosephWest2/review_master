// entry: go.imp.module-replace-vendored
package main

import (
    "ex.org/d"
    "ex.org/u"
)

func main() {
    // The vendor directory beside the go.work applies.
    d.Find()
    //^ list vendored, here
    // It never holds a module the workspace uses.
    u.Find()
    //^ jump u-find
}
