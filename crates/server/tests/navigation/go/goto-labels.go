// entry: all.def.goto-labels
//
// `goto done` names the label `done:` in the same function. In Go the reader
// gets plain text: the label is not a link.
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
