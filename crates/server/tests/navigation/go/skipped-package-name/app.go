// entry: go.imp.package-name
package shop

import (
    "errors"
    "text/template"

    "ex.org/shop/archive"
    "ex.org/shop/go-lib"
    more "ex.org/shop/more/template"
    //^ jump app.go:10
    "example.com/core/v2"
)

func open(r *archive.Reader) error {
    //       ^ jump app.go:8
    archive.Open(archive.Options{Level: 1})
    //^ jump app.go:8
    //           ^ jump app.go:8
    _ = archive.Map[int]{}
    //  ^ jump app.go:8
    _ = new(archive.Raw)
    //      ^ jump app.go:8
    // The package clause names it, not the path.
    lib.Run()
    //^ jump app.go:9
    template.New("")
    //^ jump app.go:6
    more.Run()
    //^ jump app.go:10
    core.Run()
    //^ jump app.go:12
    _ = box{}
    //  ^ jump package-type
    return errors.New("")
    //     ^ jump app.go:5
}

type box struct{ archive int }
//   ^ def package-type
//               ^ def field

func later() {
    const errors = errors.ErrUnsupported
    //    ^ def constant
    //             ^ jump app.go:5
    _ = errors
    //  ^ jump constant
    _ = archive.Raw
    //  ^ jump app.go:8
    type archive struct{ next *archive }
    //   ^ def type
    //                         ^ jump type
    _ = archive{}
    //  ^ jump type
}

func (lib *box) hidden(archive *box, n names) {
    //^ def receiver
    //                 ^ def parameter
    archive.hidden(nil, n)
    //^ jump parameter
    lib.hidden(nil, n)
    //^ jump receiver
    errors := n
    //^ def variable
    errors.lib++
    //^ jump variable
    _ = box{archive: 1}
    //      ^ jump field
}

func alias() {
    _ = archive.Raw
    //  ^ jump app.go:8
    type archive = box
    //   ^ def alias
    _ = archive{}
    //  ^ jump alias
}
