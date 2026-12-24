// entry: java.imp.nested-and-qualified-types
package app;

class PrivateBase {
    private static class C {}
    //                   ^ def private-c
    C own;
  //^ jump private-c
}

class Trial extends PrivateBase {
    C field;
  //^ jump top-c
}

class Across extends base.Restricted {
    C field;
  //^ jump top-c
    Protected inherited;
    // ^ jump protected
}

class Same extends PackageBase {
    C field;
  //^ jump package-c
}

class PackageBase {
    static class C {}
    //           ^ def package-c
}

class Implements implements base.Restricted.Contract {
    Nested member;
    // ^ jump nested
}

class Local {
    void method() {
        class C {}
        //    ^ def local-only
    }
    C field;
  //^ jump top-c
}

class Mixed extends PackageBase implements base.Restricted.Contract {
    C field;
  //^ jump package-c
}

class Back extends base.Bridge {
    C field;
  //^ jump top-c
}

class EnclosingBase {
    private static class C {}
    //                   ^ def enclosing-private
    static class Child extends EnclosingBase {
        C field;
      //^ jump enclosing-private
    }
}
