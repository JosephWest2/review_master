// entry: go.imp.module-replace-directory
package main

import (
    "ex.org/any"
    "ex.org/both"
    "ex.org/cert"
    "ex.org/dep"
    "ex.org/fall"
    "ex.org/other"
    "ex.org/pair"
    "ex.org/same"
    "ex.org/slash"
)

func main() {
    same.Find()
    //   ^ jump same-find
    // Only another version is replaced, so Go builds a download.
    other.Find()
    //    ^ list other-find
    any.Find()
    //  ^ jump any-find
    dep.Find()
    //  ^ list dep-find
    both.Find()
    //   ^ list bothall-find, both12-find
    pair.Find()
    //   ^ jump pair12-find
    cert.Find()
    //   ^ jump cert106-find
    fall.Find()
    //   ^ jump fallall-find
    slash.Find()
    //    ^ jump slash-find
}
