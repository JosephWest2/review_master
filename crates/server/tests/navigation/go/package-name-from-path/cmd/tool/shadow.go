// entry: go.imp.package-name-from-path
//
// Controls: a parameter is not the import it shadows. A member of a value
// gets a list.
package main

import "github.com/other/thing/v3"

type kit struct{ Do func() }
//               ^ def kit-do

var core kit
//  ^ def core-var

var _ = thing.Do
//            ^ outside; known failure: gets list kit-do

func use(thing kit) {
    //   ^ def thing-param
    thing.Do()
    //    ^ list kit-do
    _ = thing
    //  ^ jump thing-param
}
