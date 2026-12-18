// entry: rust.def.lifetimes
//
// `'s` is a lifetime. It is a different name from the parameter `s`, and a
// use of `'s` should never land on the parameter. The lifetime's declaration
// in `<'s>` is not a name the reader can follow, so the right answer for a
// use of `'s` is nothing.
fn first<'s>(s: &'s str) -> &'s str {
//           ^ def param
//                ^ nothing; known failure: gets jump param
//                            ^ nothing; known failure: gets jump param
    s
//  ^ jump param
}

// Control: a lifetime that shares no name with a parameter.
fn second<'a>(text: &'a str) -> &'a str {
//                    ^ nothing
    text
}
