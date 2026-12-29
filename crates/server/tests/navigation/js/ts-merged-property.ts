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
// Another constant of a namespace's name is not merged with it.
declare const parts: number;
declare namespace Machine { namespace parts { const wheel: 1 } }
//                                                  ^ def wheel
declare let turning: typeof Machine.parts.wheel;
//                                        ^ jump wheel
// A type beside a namespace is not in it.
declare namespace Shed { namespace Box {} type Beside = 1; let a: Box.Beside; }
//                                                                    ^ nothing
// A block can keep a namespace of the same name to itself.
namespace Shut { namespace Room { export type Key = 1 } }
namespace Shut { export namespace Room { export type Key = 2 } }
//                                                   ^ def key
declare let entry: Shut.Room.Key;
//                           ^ jump key; known failure: gets nothing
