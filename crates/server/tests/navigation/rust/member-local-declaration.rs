// entry: rust.def.member-name-vs-namesake
//
// A binding or lifetime declared inside a method is a local, not a member:
// its own name jumps to itself even where a member of that name exists.
struct S {
    count: u32,
}

impl S {
    fn run<'a>(&self, text: &'a str) -> &'a str {
        //  ^ def lifetime
        //  ^ jump lifetime
        //                    ^ jump lifetime
        let count = self.count;
        //  ^ def local
        //  ^ jump local
        if count > 0 { text } else { "" }
        // ^ jump local
    }
}
