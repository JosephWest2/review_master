// entry: ts.mem.namespace-members
// A `var` in a namespace is visible in its block, like the module's own.
declare module "path" {
    export var sep: string;
    //         ^ def sep
    export module posix {
        export var sep: string;
        //         ^ def posix-sep
        //         ^ jump posix-sep; known failure: gets list sep, posix-sep
    }
}

// A namespace of types beside a variable of its name.
declare module "sinon" {
    module Sinon {
        interface Static {}
        //        ^ def static
    }
    var Sinon: Sinon.Static;
    //  ^ def sinon-var
    //  ^ jump sinon-var
    //               ^ jump static
}

// The same at the top level of a declaration file.
declare namespace gulp { interface Gulp {} }
declare var gulp: gulp.Gulp;
//          ^ def gulp
export = gulp;
//       ^ jump gulp

// Each ambient module is a scope of its own.
declare module "zlib" {
    export namespace constants { const Z_OK: number; }
    //               ^ def zlib-constants
    //               ^ jump zlib-constants
}
declare module "os" {
    export var constants: { signals: number };
}
