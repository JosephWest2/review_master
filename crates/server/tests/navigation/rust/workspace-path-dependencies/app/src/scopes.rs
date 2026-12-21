// entry: rust.imp.workspace-path-dependencies
//
// `as _` binds no name, so a `_` placeholder is not the trait.
use shapes::Shape as _;
// A glob from another file is not followed.
use geometry::nodes::*;

pub fn placeholder() -> Vec<u8> {
    let items: Vec<_> = Vec::new();
//                 ^ nothing
    items
}

// An import in an inline module does not answer outside it.
pub fn outer(_: Node) {}
//              ^ jump geom-node; known failure: gets list geom-node, shapes-node

mod tests {
    use shapes::Node;
}
