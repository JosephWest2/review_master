// entry: all.def.goto-labels
//
// `goto done` names the label `done:` in the same method.
class Flow {
    static int Find(int[] xs) {
        foreach (var x in xs) {
            if (x < 0) goto done;
            //              ^ jump label
        }
    done:
//  ^ def label
        return 0;
    }

    // `goto case Red` names a constant, not a label.
    const int Red = 1;
    //        ^ def red
    static void Pick(int c) {
        switch (c) {
            case Red: break;
            case 2: goto case Red;
            //                ^ jump red
        }
    }

    // Two blocks of one method can each have a label of the same name.
    static int Twice(bool a, int[] xs) {
        if (a) {
            foreach (var x in xs) { if (x < 0) goto found; }
            //                                      ^ jump first-found
            return 0;
        found:
//      ^ def first-found
            return 1;
        } else {
            foreach (var x in xs) { if (x > 0) goto found; }
            //                                      ^ jump second-found
            return 0;
        found:
//      ^ def second-found
            return 2;
        }
    }

    // Under `#if`, the parser reads `case 2:` as a label named case.
    static int Size(int c) {
        switch (c) {
            case 1:
                return 1;
#if WIDE
            case 2:
//          ^ nothing
                return 2;
#endif
        }
        return 0;
    }
}
