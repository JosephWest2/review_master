// entry: go.def.struct-literal-key
//
// An embedded field is named by its type, also beside a parameter of the
// same name.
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

// Another struct's field of the same name does not make the key a promoted
// field: this struct embeds the type.
type BaseLog struct{}
//   ^ def baselog-type

type Sink struct{ BaseLog BaseLog }

type Writer struct{ BaseLog }

var writer = Writer{BaseLog: BaseLog{}}
//                  ^ jump baselog-type
