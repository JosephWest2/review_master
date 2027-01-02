// entry: go.imp.module-replace-vendored
package a

import (
    "ex.org/d"
    "ex.org/fork"
    "ex.org/late"
    "ex.org/r/lib"
)

func run() {
    // modules.txt lists the copy, so Go builds it.
    d.Find()
    //^ jump vendored
    _ = d.Box{Size: 1}
    //        ^ jump vendored-size
    // Only the copy that Go does not build has it.
    _ = d.Box{New: 1}
    //        ^ list here-new
    // Not vendored yet: Go does not build it.
    late.Find()
    //   ^ list late-find
    // Replaced by a download, which is what is vendored.
    fork.Find()
    //   ^ outside
    lib.Find()
    //  ^ jump lib-find
}
