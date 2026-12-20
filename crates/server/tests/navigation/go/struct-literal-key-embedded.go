// entry: go.def.struct-literal-key
//
// An embedded field is named by its type, also beside a parameter of the
// same name. A struct never embeds itself, so a key named like the struct
// is a type from elsewhere.
package app

import "time"

type base struct{}
//   ^ def base-type

type conn struct{ base }

func newConn(base base) conn {
    //       ^ def base-param
    return conn{base: base}
    //          ^ jump base-type
    //                ^ jump base-param
}

type Time struct{ time.Time }
//   ^ def time-type

var now = Time{Time: time.Now()}
//             ^ outside; known failure: gets list time-type
