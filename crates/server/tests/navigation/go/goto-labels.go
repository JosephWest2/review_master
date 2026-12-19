// entry: all.def.goto-labels
//
// `goto done` names the label `done:` in the same function, and should jump
// to it. Today the label is not a link. The fixture records that as plain text
// rather than as a known failure, because the label declaration is not a
// name a `def` marker can point at (see the README).
package flow

func find(xs []int) int {
    for _, x := range xs {
        if x < 0 {
            goto done
            //   ^ plain text
        }
    }
done:
    return 0
}
