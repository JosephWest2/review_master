// entry: all.def.goto-labels
//
// `goto done` names the label `done:` in the same method. In C# the reader
// gets nothing on the label.
class Flow {
    static int Find(int[] xs) {
        foreach (var x in xs) {
            if (x < 0) goto done;
            //              ^ nothing
        }
    done:
        return 0;
    }
}
