// entry: java.imp.single-type-import-precedence

package app;

import static org.example.Util.helper;
import static org.example.Util.check;
import base.Dup;

// A supertype that no single type answers is searched in every type it can
// be.
class FromDup extends Dup {
    void h() {
        helper();
        // ^ list dup-helper
    }
}

class Outer {
    static class C {
        static void check() {}
        //          ^ def sibling-check
    }

    static class D extends C {
        void h() {
            check();
            // ^ list sibling-check
        }
    }
}
