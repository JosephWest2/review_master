// entry: java.imp.single-type-import-precedence
//
// An import from a package no file declares is outside only where nothing
// in the snapshot can bind the name first: an enum constant in a `case`
// label, or a member a supertype in the snapshot declares.
package app;

import static org.assertj.core.api.Assertions.assertThat;
import java.io.IOException;
import java.util.Map.Entry;
import java.util.logging.Logger;
import java.util.logging.Log;
import static org.example.Values.Other;
import base.Base;

class A {
    enum Kind { IOException, Other }
    //          ^ def kind-io

    static int f(Kind k) throws IOException {
        switch (k) {
            case IOException: throw new IOException();
            //   ^ list kind-io
            default: return 0;
        }
    }
}

class B extends Base {
    void g() {
        assertThat("x");
        // ^ list base-assert
        Entry e = null;
        // ^ jump base-entry
        int y = Logger;
        //      ^ list base-logger
        Log.Inner i = null;
        //^ jump base-log
        Log.make();
        //^ list base-log
        Object o = Other;
        //         ^ outside
    }
}

class Unrooted extends Missing {
    Entry e;
    // ^ outside
}
