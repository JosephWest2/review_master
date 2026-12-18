// entry: rust.def.lifetimes
//
// `'s` is a lifetime. It is a different name from the parameter `s`. A use
// of `'s` should go to the lifetime's declaration in `<'s>`, and neither the
// declaration nor a use should land on the parameter.
fn first<'s>(s: &'s str) -> &'s str {
//        ^ def lifetime
//        ^ nothing; known failure: gets jump param
//           ^ def param
//                ^ jump lifetime or nothing; known failure: gets jump param
//                            ^ jump lifetime or nothing; known failure: gets jump param
    s
//  ^ jump param
}

// Control: a lifetime that shares no name with a parameter.
fn second<'a>(text: &'a str) -> &'a str {
//                    ^ nothing
    text
}
