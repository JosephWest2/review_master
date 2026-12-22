// entry: all.def.skipped-file-marks-side-incomplete
//
// The index skips Hidden.java (its last line is too long). It spells
// Hidden, so it may declare Use's superclass, which may inherit helper()
// from Mid: the call is not taken outside through the static import.
package app;

import static org.example.Util.helper;

class Use extends Hidden {
    void h() {
        helper();
        // ^ list mid-helper
    }
}
