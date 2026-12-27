#! [allow(dead_code)] use shop::Bill;
//                              ^ plain text
// entry: rust.def.spaced-inner-attribute
//
// The grammar reads the whole first line as a `#!` line. An item after the
// attribute is missing, and nothing takes its place.
mod shop {
    pub struct Bill;
    //         ^ def shop
}
mod tax {
    pub struct Bill;
    //         ^ def tax
}
fn main() {
    print(Bill);
//        ^ nothing
//  ^ nothing
}
