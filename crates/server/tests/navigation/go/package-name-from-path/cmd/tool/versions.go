// entry: go.imp.package-name-from-path
//
// A package outside the snapshot whose path ends in a major version may be
// named for the version or for the segment before it. The segment before it
// is no import where another file of the package declares that name.
package main

import "github.com/acme/core/v2"

func versions() {
    _ = v2.Pod{}
    //     ^ outside
    core.Do()
    //   ^ list kit-do
    _ = core
    //  ^ jump core-var
}
