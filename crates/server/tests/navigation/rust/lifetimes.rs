// entry: rust.def.lifetimes
//
// `'s` is a lifetime. It is a different name from the parameter `s`. A use
// of `'s` should go to the lifetime's declaration in `<'s>`, and neither the
// declaration nor a use should land on the parameter.
fn first<'s>(s: &'s str) -> &'s str {
//        ^ def lifetime
//        ^ jump lifetime
//           ^ def param
//                ^ jump lifetime
//                            ^ jump lifetime
    s
//  ^ jump param
}

// A lifetime that shares no name with a parameter.
fn second<'a>(text: &'a str) -> &'a str {
//         ^ def lifetime-a
//                    ^ jump lifetime-a
    text
}

// A lifetime declared on an impl covers its methods.
struct Words<'t>(&'t str);
impl<'t> Words<'t> {
//    ^ def impl-t
    fn get(&self, t: u8) -> &'t str {
    //                        ^ jump impl-t
        self.0
    }
}

// A `for<'a>` before a where predicate's type covers its bounds too.
fn each<F>(f: F)
where
    for<'b> F: Fn(&'b str),
    //   ^ def hrtb-b
    //              ^ jump hrtb-b
{
}
