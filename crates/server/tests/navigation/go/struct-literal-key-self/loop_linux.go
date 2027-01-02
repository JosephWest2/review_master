// entry: go.def.struct-literal-key
//
// A struct can embed a pointer to itself. A twin under another build tag
// declares the same type, so the key gets both.
package app

type Loop struct{ *Loop }
//   ^ def linux-loop

var loop = Loop{Loop: nil}
//              ^ list linux-loop, windows-loop
