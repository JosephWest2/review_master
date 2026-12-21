// entry: go.def.new-expression
//
// Go 1.26 lets `new` take a value as well as a type. The file parses
// cleanly, so names after each call keep their scope: the strings are not
// read as code, a function literal keeps its body, and `route` below still
// jumps to its own declaration.
package app

type Route struct {
    pattern *string
    limit   *int64
    close   *func(error)
}

func routes(base int64) []Route {
    //      ^ def base
    route := Route{pattern: new("/{user}/{repo}/{kind:issues|pulls}")}
//  ^ def route
    route.limit = new(int64(base) + 1)
    //                      ^ jump base
    route.close = new(func(err error) {
        //                 ^ def err
        _ = err
        //  ^ jump err
    })
    count := base
//  ^ def count
    route.limit = new(count)
    //                ^ jump count
    route.limit = new(min(count, base))
    //                    ^ jump count
    return []Route{route}
    //             ^ jump route
}
