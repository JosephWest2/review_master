// entry: java.imp.member-type-past-unreadable-supertype
//
// A supertype that cannot be read could declare a member type of the name,
// so these give the answer the package and imports give (#556).
package app;

class Unreadable {
    static class C {}
    //           ^ def unreadable-c

    static class Amb extends dup.Dup {
        C read;
      //^ list a-dup-c, b-dup-c; known failure: gets jump top-c
    }

    static class Unread extends Exception {
        C maybe;
      //^ jump unreadable-c; known failure: gets jump top-c
    }
}
