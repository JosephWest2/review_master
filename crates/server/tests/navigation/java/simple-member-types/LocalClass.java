// entry: java.imp.member-type-other-contexts
package localclass;

class T {
    static class C {}
               //^ def outer-local
    void f() {
        class Local {
            C field;
          //^ jump outer-local; known failure: gets jump top-local
        }
    }
}
