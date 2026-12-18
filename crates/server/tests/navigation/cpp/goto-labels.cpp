// entry: all.def.goto-labels
//
// `goto done` names the label `done:` in the same function.
int find(const int *xs, int n) {
    for (int i = 0; i < n; i++) {
        if (xs[i] < 0) goto done;
        //                  ^ jump label
    }
    return 1;
done:
// ^ def label
    return 0;
}
