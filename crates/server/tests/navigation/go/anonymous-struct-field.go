// entry: go.def.anonymous-struct-field
//
// A field of an anonymous struct is named only through a value or as a key,
// never by its bare name, so a parameter's type that shares the field's name
// still names the import, as in containerd's events exchange test.
package app

import "io/fs"

func both(fs fs.FS, ev struct{ fs fs.FS }) {}
//           ^ jump anonymous-struct-field.go:8
//                                ^ jump anonymous-struct-field.go:8

func result(ev []struct{ fs fs.FS }) (fs fs.FS) { return nil }
//                          ^ jump anonymous-struct-field.go:8
//                                       ^ jump anonymous-struct-field.go:8

var literal = func(ev []struct{ fs fs.FS }) (fs fs.FS) { return nil }
//                                 ^ jump anonymous-struct-field.go:8
//                                              ^ jump anonymous-struct-field.go:8

func body(ev struct{ fs fs.FS }) { fs.ReadFile(ev.fs, "") }
//                                 ^ jump anonymous-struct-field.go:8
