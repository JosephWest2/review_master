// entry: java.imp.nested-and-qualified-types
package app;

class X {
    Object o = new Object() {
        class C {}
        //    ^ def anonymous-c
    };
    C field;
  //^ list top-c, anonymous-c
}

class Y {
    Object o = new base.Base() {
        class C {}
        //    ^ def own-c
        C field;
      //^ list own-c, top-c
    };
}
