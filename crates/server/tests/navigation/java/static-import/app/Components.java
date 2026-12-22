// entry: java.imp.static-import
//
// A record component, its accessor and a for-each variable named like a
// static import are the local declaration, as is each declaration's own name.
package app;

import static util.Names.fld;
import static util.Names.val;

record Plain(int fld) {
//               ^ def component
//               ^ jump component
    Plain { if (fld < 0) throw new IllegalArgumentException(); }
    //          ^ jump component
    int get() { return fld; }
    //                 ^ jump component
}

record Accessor(int val) {
//                  ^ def accessor
    int get() { return val(); }
    //                 ^ jump accessor
    class Inner { int get() { return val(); } }
    //                               ^ jump accessor
}

record Declared(int val) {
//                  ^ def declared-component
//                  ^ jump declared-component
    public int val() { return val; }
    //         ^ def declared-accessor
    //         ^ jump declared-accessor
    //                        ^ list declared-component, declared-accessor
    int get() { return val(); }
    //                 ^ jump declared-accessor
}

class Loops {
    int count() {
        for (String fld : new String[0]) return fld.length();
        //          ^ def each
        //          ^ jump each
        //                                      ^ jump each
        return fld;
        //     ^ jump static-fld
    }
}
