// entry: rust.imp.glob-use
//
// A name before `::` is a module or type, never the function `made` the glob
// supplies. Modules in scope are not looked up here, so this stays the list.
use crate::made::*;

fn make() {
    made::made();
//  ^ list made-module, made
}
