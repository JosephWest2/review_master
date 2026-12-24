// entry: java.imp.member-type-other-contexts
package nestedbase;

class T {
    static class B { static class C {} }
                                //^ def base-c
    static class S extends B {
        C c;
      //^ list base-c
    }
}
