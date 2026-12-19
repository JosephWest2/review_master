// entry: all.def.break-continue-labels
//
// `break outer` names the label `outer:`, not the field named outer.
class Grid {
    int outer = 0;
    //  ^ def field

    int scan(int[][] rows) {
        outer:
        // ^ def label
        for (int[] row : rows) {
            for (int v : row) {
                if (v < 0) break outer;
                //               ^ jump label; known failure: gets jump field
            }
        }
        return outer;
        //     ^ jump field
    }

    // Control: a label with no namesake. Today it gets nothing, not a wrong
    // jump.
    void walk(int[] row) {
        loop:
        // ^ def free-label
        for (int v : row) {
            if (v < 0) break loop;
            //               ^ jump free-label; known failure: gets nothing
        }
    }
}
