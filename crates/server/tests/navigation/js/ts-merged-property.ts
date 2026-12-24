// entry: ts.mem.namespace-members
// From @types/dojo and @types/alpinejs: a property is not a type.
declare namespace dojox {
  interface gfx { Point(): void }
  namespace gfx {
    class Point { x: 1 }
    //    ^ def point
    interface Use { p: dojox.gfx.Point }
    //                           ^ jump point
  }
}
declare class Server { Options: number; static Kind: number }
declare namespace Server { interface Options { a: 1 } namespace Kind { type T = 1 } }
//                                   ^ def options
//                                                                          ^ def kind-t
declare let server: [Server.Options, Server.Kind.T];
//                          ^ jump options
//                                               ^ jump kind-t
// From @types/node-forge: a constant only merges with a namespace of types, so
// the property comes from the constant.
declare const md: { sha512: { k: 1 }; all: typeof md.sha512; type: md.sha512.Digest };
//                  ^ def sha512
//                                                   ^ list sha512
//                                                                           ^ jump digest
declare namespace md { namespace sha512 { interface Digest { x: 1 } } }
//                                                  ^ def digest
declare module "forge" {
  var pki: { rsa: number };
  //         ^ def rsa
  namespace pki { namespace rsa { type Key = 1 } }
  let copy: typeof pki.rsa;
  //                   ^ list rsa
}
