// entry: go.def.struct-literal-key-unseen-type
//
// A key of a C struct through cgo is the C field, as in Go's own cgo tests,
// never a variable of the package.
package main

import "C"

var _ = C.struct_pair{
    b: 1,
//  ^ nothing
}

var b = 2
