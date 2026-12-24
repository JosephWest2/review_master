// entry: go.imp.module-in-workspace
package main

import (
    "ex.org/a"
    "ex.org/c"
    "ex.org/d"
    "ex.org/e"
    "ex.org/f"
    "ex.org/g"
    "ex.org/g/own"
    "ex.org/gen"
    "ex.org/h"
    "ex.org/j"
    "ex.org/k"
    "ex.org/n"
    "ex.org/p"
)

func main() {
    // The go.work replaces a: it builds ./w.
    a.Find()
    //^ list a-find, w-find
    // The workspace builds a module it uses from its own directory, whatever
    // the go.mod says: replaced with another directory or a download,
    // required, or not mentioned.
    c.Find()
    //^ jump wc-find
    d.Find()
    //^ jump d-find
    f.Find()
    //^ jump f-find
    g.Find()
    //^ jump g-find
    h.Find()
    //^ jump h-find
    p.Find()
    //^ jump p-find
    // Another used module requires a higher version than the replaced one.
    e.Find()
    //^ list e-find
    // The go.work uses j and replaces it with another directory.
    j.Find()
    //^ list j-find, wh-find
    // Two used directories declare k.
    k.Find()
    //^ list k-find, k2-find
    // The workspace does not touch the replacement.
    n.Find()
    //^ jump n-find
    // A directory of g with a go.mod that the workspace does not use.
    own.Find()
    //  ^ list own-find
    // A used directory with no Go files here, as when they are generated.
    gen.Find()
    //  ^ outside
}
