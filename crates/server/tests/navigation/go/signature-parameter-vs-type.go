// entry: go.def.signature-parameter-vs-type
//
// A parameter of an interface method or a function type names only itself,
// also when a type or alias of the package has its name. A package named
// like the parameter still qualifies the parameter's type.
package app

import "time"

type message struct{}

type alias = any

type Resolver interface {
    Find(message string, alias int) error
    //   ^ def find-message
    //                   ^ def find-alias
    //   ^ jump find-message
    //                   ^ jump find-alias
}

type Handler func(message string) error
//                ^ def handler-message
//                ^ jump handler-message

type Clock interface {
    Wait(time time.Duration)
    //        ^ outside
}

type Timer func(time time.Duration)
//                   ^ outside
