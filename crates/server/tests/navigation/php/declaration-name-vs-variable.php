<?php
// entry: php.def.declaration-name-vs-variable
//
// A method's or function's own name is its declaration, even when a
// variable in it has the same name (Composer's `download()` assigning
// `$download`). A PHP method declaration gives the list every PHP method
// declaration gives, of every method of that name in the repository: here
// only itself.
class Store {
    public function download($id) {
    //              ^ def method
    //              ^ list method
        $download = $id;
    //   ^ def local
        return $download;
    //          ^ jump local
    }
}

function helper($helper) {
//       ^ def function
//       ^ jump function
//               ^ def param
    return $helper;
//          ^ jump param
}
