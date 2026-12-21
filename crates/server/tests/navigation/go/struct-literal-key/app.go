// entry: go.def.struct-literal-key
//
// In `Server{addr: addr}` the key names the field Server.addr. Only the
// value is the local.
package app

type Server struct{ addr string }
//   ^ def server-type
//                  ^ def field

func g() *Server {
    addr := "y"
    // ^ def laddr
    return &Server{addr: addr}
    //             ^ jump field
    //                   ^ jump laddr
}

// An embedded field is named by its type, which is what a key finds.
type Wrapper struct{ Server }

func w() Wrapper {
    return Wrapper{Server: Server{}}
    //             ^ jump server-type
}

// So is one in an anonymous struct.
var anonymous = struct{ Server }{Server: Server{}}
//                               ^ jump server-type

// Control: a map literal's key is a value.
func h() map[string]int {
    keyName := "a"
    // ^ def key-name
    return map[string]int{keyName: 1}
    //                    ^ jump key-name
}
