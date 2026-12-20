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
                //               ^ jump label
            }
        }
        return outer;
        //     ^ jump field
    }

    // A label with no namesake.
    void walk(int[] row) {
        loop:
        // ^ def free-label
        for (int v : row) {
            if (v < 0) break loop;
            //               ^ jump free-label
        }
    }

    // Two loops in a row can use the same label.
    void twice(int[] row) {
        retry:
        // ^ def first-retry
        for (int v : row) {
            continue retry;
            //       ^ jump first-retry
        }
        retry:
        // ^ def second-retry
        for (int v : row) {
            continue retry;
            //       ^ jump second-retry
        }
    }
}
