// entry: go.def.member-name-vs-package-name
//
// A variable declared inside a method is a local, not a member: its own
// name jumps to itself even where a member of that name exists.
package p

type S struct{ count int }

func (s *S) Run() int {
    count := s.count
    //^ def local
    //^ jump local
    return count
    //     ^ jump local
}
