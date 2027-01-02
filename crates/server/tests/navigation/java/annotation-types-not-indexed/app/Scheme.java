// entry: java.def.annotation-types-not-indexed
//
// An annotation names a type, never a field of the same name (Halo's
// `@GVK(...)` beside a constant `GVK`). Annotation types are not
// recognised yet (#346), so the jump to the type is a known failure.
package app;

class Scheme {
    static final String GVK = "gvk";
    //                  ^ def field

    @GVK(group = "halo")
//   ^ jump annotation; known failure: gets nothing
    static class Post {}

    String name() { return GVK; }
    //                     ^ jump field
}
