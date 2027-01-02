// entry: all.def.skipped-file-marks-side-incomplete
//
// The index skips engine/engine.go (its last line is too long), so no
// indexed file is in package engine. The import renames it, so the name `e`
// is not spelled there: the import path is what ties it to the skipped
// file, and the answer on `Start` is not "defined outside".
package app

import e "engine"

func run() {
    defer e.Start()
    //    ^ jump app/app.go:9
    //      ^ nothing
}
