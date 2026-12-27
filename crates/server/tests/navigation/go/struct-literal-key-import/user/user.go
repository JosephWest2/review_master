// entry: go.def.struct-literal-key
package user

type User struct{ Name string }
//   ^ def user-type
//                ^ def user-name

type Attr struct{ Size int }
//                ^ def user-size

const Limit = 10
//    ^ def user-limit

type Labels map[string]string

type Table map[string]struct{ k, Name int }
//                               ^ def table-name

type List []struct{ Idx string }
//                  ^ def list-idx

type Range struct{}
//   ^ def range-type

type Position struct{ Range Range }
//                    ^ def position-range

type Params struct{ Position }

type Meta struct{}
//   ^ def meta-type

type Request struct {
    Name string
//  ^ def request-name
    Meta
}

// The fields of a struct in a method body are not the receiver's.
func (r *Request) Key() any {
    return struct {
        Name string
        Meta Meta
    }{r.Name, r.Meta}
}
