// entry: go.imp.module-replace-directory
package main

import "ex.org/g"

func main() {
    // A workspace of this module alone selects the version this go.mod requires.
    g.Find()
    //^ jump g-find
}
