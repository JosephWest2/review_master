// entry: go.def.anonymous-struct-field
//
// A field of an anonymous struct is no answer for a bare name in another
// file of the package or in another package, and neither is a method of an
// anonymous interface, as in Go's `reflect/all_test.go`.
package m

var table = []struct {
    limit int
    probe interface{ alpha() }
}{}
