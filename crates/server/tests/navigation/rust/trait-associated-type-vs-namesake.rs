// entry: rust.def.trait-associated-type-vs-namesake
//
// A trait's associated type is named at its own declaration or through
// `Self::` in the trait. A bare name in the trait body is the outer type.
struct SerializeSeq<E>(E);
//     ^ def seq-struct

trait Serializer {
    type SerializeSeq;
    //   ^ def seq-trait
    //   ^ list seq-trait
    type Payload;
    //   ^ def payload
    //   ^ list payload

    fn seq(&self) -> Self::SerializeSeq;
    //                     ^ jump seq-trait
    fn outer(&self) -> SerializeSeq<u8>;
    //                 ^ jump seq-struct
}

struct Holder;

impl Serializer for Holder {
    type SerializeSeq = SerializeSeq<u8>;
    //   ^ def seq-impl
    type Payload = ();

    fn seq(&self) -> Self::SerializeSeq {
        //                 ^ jump seq-impl
        SerializeSeq(0)
    }
    fn outer(&self) -> SerializeSeq<u8> {
        SerializeSeq(0)
    }
}

fn through<T: Serializer>(_: T::Payload, _: <T as Serializer>::Payload) {}
//                              ^ list payload; known failure: gets list
//                                                             ^ list payload; known failure: gets list

trait Fallible {
    type Residual;
}

fn residual(_: Holder::Residual) {}
//                     ^ nothing
