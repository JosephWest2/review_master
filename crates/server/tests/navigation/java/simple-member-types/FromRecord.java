// entry: java.imp.member-type-other-contexts
package fromrecord;

class Plain {
    static class C {}
               //^ def from-a
}
record A() {
    static class B extends Plain {}
}
class T extends A.B {
    C f;
  //^ jump from-a; known failure: gets jump top-from
}
