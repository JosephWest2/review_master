// entry: go.imp.no-go-mod-directory-match
package main

import (
    "ex.org/m"
    "util"
)

func main() {
    util.Help()
    //   ^ jump help
    m.Make()
    //^ outside
}
