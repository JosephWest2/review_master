// entry: go.imp.module-replace-directory
package main

import (
    "ex.org/a"
    "ex.org/c"
    "ex.org/d"
)

func main() {
    // The go.work replaces a: it builds ./w.
    a.Find()
    //^ list a-find, w-find
    // The workspace uses another directory declaring ex.org/c.
    c.Find()
    //^ list c-find, wc-find
    // The workspace uses the replacement itself.
    d.Find()
    //^ jump d-find
}
