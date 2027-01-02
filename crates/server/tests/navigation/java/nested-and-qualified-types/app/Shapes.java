// entry: java.imp.nested-and-qualified-types
//
// A nested type is imported, and a type is named, by its package and the
// types that enclose it: `import a.b.Outer.Inner;`, `a.b.Outer.Inner x;`
// and `Outer.Inner x;` with `Outer` imported. Each part names a type when
// the snapshot declares it under that path. A type of `java.util` is
// outside, even where a class in the snapshot has a nested type of that
// name.
package app;

import shapes.Outer;
//            ^ jump outer
import shapes.Outer.Inner;
//            ^ jump outer
//                  ^ jump inner
import shapes.Outer.Inner.Deep;
//                        ^ jump deep
import java.util.Map;
import shapes.Format.Iso;

class Shapes {
    Inner a;
    // ^ jump inner
    Deep b;
    // ^ jump deep
    shapes.Outer.Inner c;
    //     ^ jump outer
    //           ^ jump inner
    Outer.Inner d = new Outer.Inner();
    // ^ jump outer
    //    ^ jump inner
    //                        ^ jump inner
    other.Holder.Inner e;
    //           ^ jump holder-inner
    final Map.Entry f = null;
    //     ^ outside
    //         ^ outside
    // A type nested in an annotation type, which is not recognised yet
    // (#346). Its package is in the snapshot, so it is never outside.
    final Iso g = null;
    //     ^ jump iso; known failure: gets list other-iso, iso
}
