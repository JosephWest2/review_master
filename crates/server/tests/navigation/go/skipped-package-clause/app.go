// entry: all.def.skipped-file-marks-side-incomplete
//
// A skipped file can only change the answers about the package its first
// lines name, and there only those about names it may declare.
package main

import (
    "slices"

    "ex.org/c/gen"
    "ex.org/c/lib"
    "ex.org/x/api"
    "ex.org/x/big"
)

func main() {
    // big/table.go says "slices", and tools/compat has a package of that name.
    slices.SortFunc()
    //     ^ outside
    lib.Open()
    //  ^ jump open
    gen.Make()
    //  ^ nothing
    _ = big.Size
    //      ^ jump size
    key := ""
    //^ def key
    _ = api.List{key: 1}
    //           ^ jump key
    _ = api.Pair{Left: nil}
    //           ^ jump left
    //                 ^ outside
    _ = api.Wrap{Pair: api.Pair{}, Twin: nil}
    //           ^ jump pair
    //                             ^ list twin
    _ = api.Twin{key: 1}
    //      ^ list twin
    //           ^ list key
}
