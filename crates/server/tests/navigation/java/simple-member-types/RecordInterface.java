// entry: java.imp.member-type-other-contexts
package recordinterface;

interface I { class C {} }
                  //^ def inherited-c
class T {
    class C {}
        //^ def outer-ri
    record R(C f) implements I {}
           //^ list inherited-c, outer-ri
}
