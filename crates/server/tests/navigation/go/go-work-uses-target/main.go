// entry: go.imp.module-replace-directory
package main

import "ex.org/f"

func main() {
    // The workspace uses only this module and the replacement.
    f.Find()
    //^ jump f-find
}
