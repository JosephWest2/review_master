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

// A function's own parameter is in scope in its body, not in its signature,
// and a parameter of a function type in the signature names only itself.
func Sleep(time ...time.Duration) int { return len(time) }
//                 ^ outside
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

// The grammar reads Go 1.26's `new(func(err error) { … })` as a function
// type followed by an error, so the literal's parameter still names its uses.
func (b *Batch) Close(old *func(error)) {
    b.closeFunc.Store(new(func(err error) {
        //                     ^ def store-err
        b.closeFunc.Store(nil)
        (*old)(err)
        //     ^ jump store-err
    }))
}
