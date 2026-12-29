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
    //        ^ jump signature-parameter-vs-type.go:8
}

type Timer func(time time.Duration)
//                   ^ jump signature-parameter-vs-type.go:8

// A function's own parameter is in scope in its body, not in its signature,
// and a parameter of a function type in the signature names only itself.
func Sleep(time ...time.Duration) int { return len(time) }
//                 ^ jump signature-parameter-vs-type.go:8
//                                                 ^ jump sleep-time
//         ^ def sleep-time

func Each(ids []int, get func(ids int) int) int { return get(ids[0]) }
//                            ^ def each-inner
//                            ^ jump each-inner
//                                                           ^ jump each-ids
//        ^ def each-ids

// A function declared without a body, as one written in assembly.
func raw(fn uintptr) (r1 uintptr)
//       ^ def raw-fn
//       ^ jump raw-fn
//                    ^ def raw-r1
//                    ^ jump raw-r1

// A function type's parameter inside a body names only itself too.
var opts = []string{}
//  ^ def opts-var

func Options() int {
    var h func(opts ...string)
    _ = h
    return len(opts)
    //         ^ jump opts-var
}

// A half-typed `var (` group, ordinary in work in progress, makes the grammar
// misread this function: the literal below it is read as a function type
// beside an error. Its parameter still names its uses. Go 1.26's
// `new(func(err error) { … })` did the same before the grammar read it.
func (b *Batch) Close(old *func(error)) {
    var (
        pending = 1
    b.closeFunc.Store(func(err error) {
        //                 ^ def store-err
        if err != nil {
        // ^ jump store-err
            (*old)(err)
        }
    })
}
