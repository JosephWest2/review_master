// entry: go.def.recovered-short-var
//
// After a stray brace, a `:=` at file level does not assign to the package's
// variable, which the function it was written in may have hidden.
package stray

var limit = 3
//  ^ def stray-limit

func size() {
    }
}
    limit := 5
//  ^ def file-limit
    use(limit)
//      ^ list stray-limit, file-limit
