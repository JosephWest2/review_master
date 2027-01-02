// entry: go.def.anonymous-struct-field
//
// Error recovery around Go 1.26's `new(expr)` cuts the table loop of fiber's
// `client/transport_test.go` short, reduced here to a loop the file ends in,
// and a key reads as a bare name. A file the grammar misreads keeps the
// anonymous struct's field as an answer, not the import.
package app

import "crypto/tls"

func dial() {
    for _, tc := range []struct {
        tls, dualStack bool
    //  ^ def case-tls
    }{
        {dualStack: true}, {tls: true},
        //                  ^ jump case-tls
