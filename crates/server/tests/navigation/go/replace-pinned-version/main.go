// entry: go.imp.module-replace-directory
package main

import (
    "ex.org/cert"
    "ex.org/twin"
    "ex.org/fall"
    "ex.org/samedir"
    "ex.org/pinsame"
    "ex.org/slash"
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
    //   ^ jump pair12-find
    riap.Find()
    //   ^ jump riap12-find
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
    cert.Find()
    //   ^ jump cert106-find
    twin.Find()
    //   ^ jump twin-find
    fall.Find()
    //   ^ jump fallall-find
    samedir.Find()
    //      ^ jump samedir-find
    pinsame.Find()
    //      ^ list pinsame-find
    slash.Find()
    //    ^ jump slash-find
}
