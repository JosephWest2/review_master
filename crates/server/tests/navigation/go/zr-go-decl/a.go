// entry: go.def.type-alias
package app

func f() int { return limit }
//                    ^ jump limit

var limit = 3
//  ^ def limit

type Handler = func() error
//   ^ def handler

func g() {
    var h Handler
//        ^ jump handler
    _ = h
}
