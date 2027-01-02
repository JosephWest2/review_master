// entry: go.imp.package-name-from-path
//
// A `v1` directory is no major version, and only gopkg.in puts a version
// after a dot, so neither says what a package outside the snapshot is named.
// A directory whose files declare two packages keeps the last segment.
package main

import (
    "example.com/kit/conf.v2"
    "k8s.io/api/apps/v1"

    "example.org/app/v2/multi"
)

func main() {
    _ = apps.Deployment{}
    //       ^ nothing
    conf.Load()
    //   ^ nothing
    _ = v1.Deployment{}
    //     ^ outside
    multi.Work()
    //    ^ list multi-work, plan9-work
    multi.Only()
    //    ^ jump only
}
