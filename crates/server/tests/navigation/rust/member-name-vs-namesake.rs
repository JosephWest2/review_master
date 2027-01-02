// entry: rust.def.member-name-vs-namesake
//
// A field's, variant's, associated type's or constant's, or type
// parameter's own name is its declaration, even when a module, type, constant
// or another item's type parameter in scope has the same name (serde's
// `content: content::Content` and `type SerializeSeq = SerializeSeq<E>`,
// helix's variant `ExpansionKind`, tokio's `const READABLE`). It gives the
// list such declarations give. Uses of the name answer as before.
mod content {
//  ^ def module
    pub struct Content;
}

struct Holder {
    content: content::Content,
    //^ def field
    //^ list field
    //       ^ jump module
}

enum ExpansionKind { Shell }
//   ^ def kind-enum

enum Token {
    ExpansionKind(ExpansionKind),
    //^ def variant
    //^ list variant
    //            ^ jump kind-enum
}

struct SerializeSeq<E>(E);
//     ^ def seq-struct

trait Serializer {
    type SerializeSeq;
    //   ^ def seq-trait
}

impl<E> Serializer for Holder2<E> {
    type SerializeSeq = SerializeSeq<E>;
    //   ^ def seq-assoc
    //   ^ list seq-assoc
    //                  ^ jump seq-struct
}

const READABLE: u8 = 1;
//    ^ def readable-global

struct Interest;
impl Interest {
    const READABLE: u8 = READABLE;
    //    ^ def readable-assoc
    //    ^ list readable-assoc
    //                   ^ jump readable-global
}

struct Holder2<N>(N);

type Boxed<T> = Vec<T>;
//         ^ def alias-t

trait Marker<A> {}

impl<T: Copy> Marker<()> for T {}
//   ^ def impl-t
//   ^ list impl-t
//                           ^ jump impl-t; known failure: gets jump alias-t

fn uses(h: Holder, t: Token) -> u8 {
    let content = content::Content;
    //  ^ def local
    let a = Holder { content };
    //               ^ jump local
    let b = Holder { content: content::Content };
    //               ^ list field
    let Holder { content: c } = b;
    //           ^ list field
    let _ = (a.content, h.content, c);
    //         ^ list field
    let _ = Token::ExpansionKind(ExpansionKind::Shell);
    //             ^ jump variant; known failure: gets list kind-enum
    match t { Token::ExpansionKind(_) => Interest::READABLE }
    //               ^ jump variant; known failure: gets list kind-enum, variant
    //                                             ^ list readable-assoc
}
