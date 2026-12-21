// entry: go.imp.package-name-from-path
//
// An unaliased import is used under the name in its package's `package`
// clause, which need not be the last segment of its path.
package main

import (
    "github.com/acme/api/core/v1"
    "github.com/acme/go-colorable"
    "github.com/other/thing/v3"
    "gopkg.in/yaml.v3"

    "example.org/app/v2"
    "example.org/app/v2/go-lib"
    "example.org/app/v2/util"
)

func main() {
    // A package in the snapshot: the package clause of its directory.
    app.Run()
    //  ^ jump run; known failure: gets list run
    lib.Find()
    //  ^ jump find; known failure: gets list find
    helpers.Help()
    //      ^ jump help; known failure: gets list help
    // A vendored copy names the package; the answer is outside.
    colorable.New()
    //        ^ outside; known failure: gets list colorable-new
    // Not in the snapshot: the conventions the go command uses.
    _ = yaml.Marshal
    //       ^ outside; known failure: gets nothing
    thing.Do()
    //    ^ outside; known failure: gets list kit-do
    // A version directory can hold a package of that name.
    _ = v1.Pod{}
    //     ^ outside
}
