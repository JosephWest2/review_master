// entry: go.imp.module-replace-directory
package main

import (
    "ex.org/any"
    "ex.org/both"
    "ex.org/dep"
    "ex.org/gone"
    "ex.org/htob"
    "ex.org/ind"
    "ex.org/other"
    "ex.org/pair"
    "ex.org/query"
    "ex.org/riap"
    "ex.org/same"
    "ex.org/short"
    "ex.org/twice"
    "ex.org/two"
)

func main() {
    same.Find()
    //   ^ jump same-find
    other.Find()
    //    ^ outside
    any.Find()
    //  ^ jump any-find
    ind.Find()
    //  ^ jump ind-find
    dep.Find()
    //  ^ list dep-find
    both.Find()
    //   ^ list bothall-find, both12-find
    htob.Find()
    //   ^ list htob12-find, htoball-find
    pair.Find()
    //   ^ list pair12-find, pairall-find
    riap.Find()
    //   ^ list riap12-find, riapall-find
    two.Find()
    //  ^ list two10-find, two12-find
    twice.Find()
    //    ^ list twice-find
    short.Find()
    //    ^ list short-find
    query.Find()
    //    ^ list query-find
    gone.Find()
    //   ^ outside
}
