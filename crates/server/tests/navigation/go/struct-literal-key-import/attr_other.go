// entry: go.def.struct-literal-key
//
// A file that declares the type is only built with that declaration. Another
// file can be built with either.
//go:build !linux

package app

type Attr struct{ Size int }
//                ^ def stub-size

var stub = Attr{Size: 1}
//              ^ jump stub-size
