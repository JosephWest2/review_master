// entry: all.def.break-continue-labels
//
// `break outer` names the label `outer:`, not the variable named outer.
package flow

func scan(rows [][]int) int {
    outer := 0
    // ^ def local
outer:
// ^ def label
    for _, row := range rows {
        for _, v := range row {
            if v < 0 {
                break outer
                //    ^ jump label
            }
        }
    }
    return outer
    //     ^ jump local
}
