// entry: go.imp.vendored
package main

import (
    "ex.org/a"
    "ex.org/a/gone"
    "ex.org/a/loose"
    "gopkg.in/b.v2"
)

func main() {
    a.Find()
    //^ jump a-find
    // The package clause names it.
    bee.Find()
    //  ^ jump b-find
    // modules.txt lists no such package, so Go does not build this copy.
    loose.Find()
    //    ^ outside
    // Listed, but not in the snapshot.
    gone.Find()
    //   ^ outside
}
