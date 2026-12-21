// entry: all.def.goto-labels
//
// `goto done` names the label `done:` in the same function.
package flow

func find(xs []int) int {
    for _, x := range xs {
        if x < 0 {
            goto done
            //   ^ jump label
        }
    }
done:
// ^ def label
    return 0
}
