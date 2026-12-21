// entry: all.doc.trailing-same-line-comment
//
// A comment after a declaration on the same line is not read as its
// documentation, and it does not stop the declaration from being found.
// A package variable jumps. A struct field used through a value gives a list.
package config

var Timeout = 3 // seconds
//  ^ def variable

type Options struct {
    Retries int // attempts
    //  ^ def field
}

func wait(o Options) int {
    return Timeout + o.Retries
    //     ^ jump variable
    //                 ^ list field
}
