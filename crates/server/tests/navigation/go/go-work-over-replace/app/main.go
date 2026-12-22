// entry: go.imp.module-replace-directory
package main

import (
    "ex.org/a"
    "ex.org/b"
    "ex.org/c"
    "ex.org/d"
    "ex.org/e"
    "ex.org/k"
    "ex.org/n"
)

func main() {
    // The go.work replaces a: it builds ./w.
    a.Find()
    //^ list a-find, w-find
    // The go.work replaces b with a download.
    b.Find()
    //^ list b-find
    // The workspace uses another directory declaring ex.org/c.
    c.Find()
    //^ list c-find, wc-find
    // The workspace uses the replacement itself: the same directory.
    d.Find()
    //^ jump d-find
    // A workspace module requires a higher version than the pinned one.
    e.Find()
    //^ list e-find
    // The workspace uses two directories declaring ex.org/k, which Go rejects.
    k.Find()
    //^ list k-find, k2-find
    // A replacement of every version, which the workspace does not touch.
    n.Find()
    //^ jump n-find
}
