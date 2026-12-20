// entry: go.def.struct-literal-key
//
// A struct can embed a pointer to itself, and a twin under another build
// tag declares the same type, so a key named like the struct gets the list.
package app

type Loop struct{ *Loop }
//   ^ def linux-loop

var loop = Loop{Loop: nil}
//              ^ list linux-loop, windows-loop
