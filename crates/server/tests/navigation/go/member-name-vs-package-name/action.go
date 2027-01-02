// entry: go.def.member-name-vs-package-name
//
// A field's or method's own name is its declaration, even when a type of
// the package has the same name (terraform's `Action Action` and
// `func (a Action) UniqueKey() UniqueKey`). It gives the list a member
// declaration gives. The type in the field's type position, a key in a
// literal and a selector still answer as before.
package app

import "net/url"

type ActionInstance struct {
    Action Action
    //^ def action-field
    //^ list action-field
    //     ^ jump action-type
    url *url.URL
    //^ def url-field
    //^ list url-field
}

func (a Action) UniqueKey() UniqueKey {
//              ^ def key-method
//              ^ list key-method
//                          ^ jump key-type
    return UniqueKey(a.Name)
    //     ^ jump key-type
}

func make() UniqueKey {
    i := ActionInstance{Action: Action{}}
    //                  ^ jump action-field
    //                          ^ jump action-type
    return i.Action.UniqueKey()
    //       ^ list action-field
    //              ^ list key-method
}
