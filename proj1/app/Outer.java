// entry: java.imp.nested-and-qualified-types
//
// A member type in scope, declared by a type around the use or inherited by
// one, hides a type of the package and a single-type import of its name.
package app;

class Outer {
    static class C {}
    //           ^ def outer-c

    static class D extends C {}
    //                     ^ jump outer-c

    C field;
  //^ jump outer-c

    class Mid {
        class C {}
        //    ^ def mid-c

        class Inner {
            C deep;
          //^ jump mid-c
        }
    }

    <C>
  // ^ def method-c
    void generic(C c) {}
    //           ^ jump method-c

    void local() {
        class C {}
        //    ^ def local-c
        C here;
      //^ jump local-c
    }
}

class Generic<C> {
    //        ^ def generic-c
    C value;
  //^ jump generic-c
}

class Sub extends base.Base {
    C inherited;
  //^ jump base-c
}

class Unread extends Exception {
    C maybe;
  //^ list top-c
}

class Top extends C {}
//                ^ jump top-c
