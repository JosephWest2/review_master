// entry: java.imp.static-import
//
// A static import named like a record component in the same package.
package app;

import static util.Names.val;

class Caller {
    int call() { return val(); }
    //                  ^ jump static-val
}
