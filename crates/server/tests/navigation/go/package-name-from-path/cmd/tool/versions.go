// entry: go.imp.package-name-from-path
//
// A package outside the snapshot whose path ends in a version may be named
// for the version, as Kubernetes API packages are, or for the segment before
// it. The segment before it is no import where another file of the package
// declares that name.
package main

import "k8s.io/api/core/v1"

func versions() {
    _ = v1.Pod{}
    //     ^ outside
    core.Do()
    //   ^ list kit-do
    _ = core
    //  ^ jump core-var
}
