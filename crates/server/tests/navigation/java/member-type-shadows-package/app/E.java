// entry: java.imp.nested-and-qualified-types
package app;

enum E {
    A {
        class C {}
        //    ^ def constant-c
        C own;
      //^ list constant-c, top-c
    };
    C field;
  //^ list top-c, constant-c
}
