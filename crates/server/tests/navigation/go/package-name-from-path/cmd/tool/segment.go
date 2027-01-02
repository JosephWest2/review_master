// entry: go.imp.package-name-from-path
//
// The last segment of a path is no name where the package clause of the
// directory gives another, so this file does not compile.
package main

import (
    "example.org/app/v2"
    "example.org/app/v2/util"
)

func segment() {
    util.Help()
    //   ^ list help
    v2.Run()
    //  ^ list run
}
