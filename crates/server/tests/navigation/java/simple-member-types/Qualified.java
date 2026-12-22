// entry: java.imp.member-type-other-contexts
package qualified;

class T {
    static class C {
               //^ def outer-qual
        class N {}
            //^ def outer-n
    }
    C.N f;
  //^ list outer-qual, top-qual
    //^ list outer-n, top-n
}
