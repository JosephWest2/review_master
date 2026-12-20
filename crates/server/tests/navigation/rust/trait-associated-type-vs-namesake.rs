// entry: rust.def.trait-associated-type-vs-namesake
//
// A trait's associated type is not yet a declaration, so its own name finds
// a type of the same name.
struct SerializeSeq<E>(E);
//     ^ def seq-struct

trait Serializer {
    type SerializeSeq;
    //   ^ def seq-trait
    //   ^ list seq-trait; known failure: gets jump seq-struct
}
