// entry: java.imp.member-type-other-contexts
package bounds;

class T {
    class C {}
        //^ def bounds-c
    @interface A {
        Class<?> x() default C.class;
                           //^ list bounds-c, bounds-top
    }
    Object o = new T() {
        C f;
      //^ list bounds-c
    };
    enum E {
        A {
            C f;
          //^ jump bounds-c; known failure: gets jump bounds-top
        }
    }
}
