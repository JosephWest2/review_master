// entry: go.def.member-name-vs-package-name
//
// The name of a package that the index does not know, as `go-geom` calls
// itself `geom`. A use of it leaves out the fields of anonymous structs,
// also beside the declaration of a field, which lists them.
package app

import "example.org/go-geom"

var points []struct{ geom string }
//                   ^ def anonymous

type box struct {
    geom geom.T
//  ^ def box-geom
//  ^ list box-geom, anonymous
    //   ^ list box-geom
}
