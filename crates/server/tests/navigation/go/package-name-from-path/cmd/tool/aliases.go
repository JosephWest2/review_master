// entry: go.imp.package-name-from-path
//
// A named import keeps its name, and takes the name the go command would
// assume from a version suffix away from an import without one.
package main

import (
    "github.com/acme/store/v2"
    store "example.org/app/v2/go-lib"
)

func aliases() {
    store.Find()
    //    ^ jump find
    store.Gone()
    //    ^ nothing
    _ = v2.Open
    //     ^ outside
}
