// entry: go.def.struct-literal-key
//
// Defined types that name each other end the lookup, and the key is read
// as any other name.
package app

type cycleA cycleB
type cycleB cycleA

func cycle(x int) cycleA {
//         ^ def cycle-param
    return cycleA{x: x}
    //            ^ jump cycle-param
}
