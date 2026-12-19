// entry: all.def.goto-labels
//
// `goto done` names the label `done:` in the same method.
class Flow {
    static int Find(int[] xs) {
        foreach (var x in xs) {
            if (x < 0) goto done;
            //              ^ jump label; known failure: gets nothing
        }
    done:
//  ^ def label
        return 0;
    }
}
