// entry: go.imp.package-name-from-path
//
// A directory whose name is not an identifier, so only its package clause
// gives the name it is imported under.
package lib

func Find() {}
//   ^ def find

type Opts struct{ Name string }
//                ^ def opts-name
