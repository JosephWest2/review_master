// entry: rust.imp.workspace-path-dependencies
//
// A nested `use` group is not read. It binds `Node` in this block, so the
// file's own import of another crate's `Node` does not answer there.
use shapes::Node;

pub fn nested() {
    use geometry::{nodes::{Node}};
    let _ = Node;
//          ^ jump geom-node; known failure: gets list geom-node, shapes-node
}
