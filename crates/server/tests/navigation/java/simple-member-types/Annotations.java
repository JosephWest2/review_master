// entry: java.imp.member-type-other-contexts
package annotations;

class T {
    @interface A { class C {} }
                       //^ def annotation-c
    C f;
  //^ list annotation-top, annotation-c
}
