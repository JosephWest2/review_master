// entry: go.imp.module-replace-directory
package app

import "ex.org/c/lib"

func run() {
    lib.Find()
    //  ^ jump e2e-find; marked without e2e/go.mod
}
