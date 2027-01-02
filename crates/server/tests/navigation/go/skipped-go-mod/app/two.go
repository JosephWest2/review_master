// entry: go.imp.module-in-workspace
package app

import "ex.org/t"

func two() {
    t.Find()
    //^ list t-find, t2-find; marked without more/t/go.mod
}
