// entry: java.imp.member-type-other-contexts
package records;

class T {
    class C {}
        //^ def outer-r
    record R(C f) {
           //^ jump record-c
        class C {}
            //^ def record-c
        R { C x = f; }
          //^ jump record-c
        C get() { return f; }
      //^ jump record-c
    }
}
