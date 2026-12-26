// entry: go.imp.vendored
package main

import (
    "ex.org/a"
    "ex.org/a/gone"
    "ex.org/a/loose"
    "ex.org/c"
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
    // A stub for other systems, and what Linux builds.
    _ = c.Attr{Size: 1}
    //         ^ list stub-size, attr-size
    // Listed, but not in the snapshot.
    gone.Find()
    //   ^ outside
}
