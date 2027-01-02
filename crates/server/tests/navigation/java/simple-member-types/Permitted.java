// entry: java.imp.member-type-other-contexts
package permitted;

class T {
    static final class C implements I {}
                     //^ def outer-permit
    sealed interface I permits C {
                             //^ jump outer-permit; known failure: gets jump permit-c
        class C {}
            //^ def permit-c
    }
}
