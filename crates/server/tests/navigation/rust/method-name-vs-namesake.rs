// entry: rust.def.method-name-vs-namesake
//
// A method's own name is its declaration, even when a module, function or
// type in scope has the same name (rust-analyzer's `fn index(&self, index:
// Idx)` inside `mod index`, cargo's and tokio's methods named like free
// functions). It gives the list every method declaration gives.
mod index {
//  ^ def module
    pub struct Table;
    impl Table {
        pub fn index(&self) -> i32 { 0 }
        //     ^ def method
        //     ^ list method
    }
}

fn helper() -> i32 { 1 }
// ^ def free

struct W;
//     ^ def type

impl W {
    fn helper(&self) -> i32 { helper() }
    // ^ def helper-method
    // ^ list helper-method
    //                        ^ jump free
    #[allow(non_snake_case)]
    fn W(&self) -> W { W }
    // ^ def w-method
    // ^ list w-method
    //             ^ jump type
}
