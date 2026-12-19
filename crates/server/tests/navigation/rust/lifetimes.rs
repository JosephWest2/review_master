// entry: rust.def.lifetimes
//
// `'s` is a lifetime. It is a different name from the parameter `s`. A use
// of `'s` should go to the lifetime's declaration in `<'s>`, and neither the
// declaration nor a use should land on the parameter.
fn first<'s>(s: &'s str) -> &'s str {
//        ^ def lifetime
//        ^ jump lifetime; known failure: gets jump param
//           ^ def param
//                ^ jump lifetime; known failure: gets jump param
//                            ^ jump lifetime; known failure: gets jump param
    s
//  ^ jump param
}

// Control: a lifetime that shares no name with a parameter. Today it gets
// nothing, not a wrong jump.
fn second<'a>(text: &'a str) -> &'a str {
//         ^ def lifetime-a
//                    ^ jump lifetime-a; known failure: gets nothing
    text
}
