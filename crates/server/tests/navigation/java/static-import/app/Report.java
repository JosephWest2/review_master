// entry: java.imp.static-import
//
// `import static a.b.C.m;` names the member `m` of class `C` in package
// `a.b`, and `import static a.b.C.*;` every static member of `C`. A use
// jumps to it when `C` is in the snapshot. A member of `java.lang.Math` is
// outside, even where a class in the snapshot has a method of that name.
package app;

import static util.Strings.trim;
//                         ^ jump trim
import static util.Strings.LIMIT;
import static util.Strings.pad;
import static util.Strings.Builder;
import static util.Strings.Builder.create;
import static util.Text.*;
import static util.Child.quote;
import static java.lang.Math.abs;
import java.util.ArrayList;
import util.Words.*;
import static java.lang.Math.max;

class Report {
    String run(String s) {
        int n = abs(-1) + max(1, 2);
        //      ^ outside
        //                ^ outside
        pad(n);
        //^ list pad-int, pad-long
        Builder b = create();
        // ^ jump builder
        //          ^ jump create
        // `import a.b.C.*;` without `static` imports C's member types only.
        Loud l = null;
        // ^ jump loud
        shout();
        // ^ list shout
        // `import static util.Text.*;` names the class util.Text, never the
        // package of that path.
        Inner i = null;
        // ^ list package-inner
        quote(s);
        // ^ jump quote; known failure: gets list quote
        return trim(s) + LIMIT + join();
        //     ^ jump trim
        //               ^ jump limit
        //                       ^ jump join
    }

    // A method of the class itself hides the imported one.
    static class Own {
        String trim(String s) { return s; }
        //     ^ def own-trim
        String run() { return trim(""); }
        //                    ^ jump own-trim
    }

    // A supertype that does not declare the name leaves the import in force.
    static class Plain extends Base {
        String run() { return join(); }
        //                    ^ jump join
    }

    // A supertype from outside the snapshot is taken to declare no such member.
    static class Outside extends ArrayList<String> {
        String run() { return join(); }
        //                    ^ jump join
    }

    // So does one the class inherits: with a supertype in the snapshot that
    // declares the name, the import is only one of the candidates.
    static class Derived extends Base {
        String run() { return trim(""); }
        //                    ^ jump base-trim; known failure: gets list trim, base-trim
    }

    // An anonymous class inherits too.
    Object anonymous = new Base() {
        String run() { return trim(""); }
        //                    ^ jump base-trim; known failure: gets list trim, base-trim
    };
}

// As does a method of an enclosing class.
class Enclosing {
    String trim(String s) { return s; }
    //     ^ def enclosing-trim
    static class Nested {
        String run() { return trim(""); }
        //                    ^ jump enclosing-trim; known failure: gets list trim, enclosing-trim
    }
}
