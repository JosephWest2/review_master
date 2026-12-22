// entry: java.imp.member-type-other-contexts
package creation;

class T {
    class C {}
        //^ def outer-new
    class B { class C {} }
                  //^ def nested-new
    B b;
    Object x = b.new C();
                   //^ jump nested-new; known failure: gets list outer-new, top-new
    C own;
  //^ jump outer-new
}
