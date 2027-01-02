// entry: go.def.struct-literal-key-unseen-type
//
// Only the import of "C" is cgo. Another package imported as C keeps the
// rule for a type the index does not see, where a lower-case key is read as
// any other name.
package main

import C "example.com/unseen/c"

var e = 1
//  ^ def e-var

var _ = C.T{e: e}
//          ^ jump e-var
